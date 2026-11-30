//! Measuring a roll's base and points: each frame developed to the
//! picture the conversion would read, and measured there, the
//! trimmed median of the frames that made it.
//!
//! A frame is measured under its own edit with the conversion and
//! everything after the working picture off
//! ([`measurement_edit`]), so the picture the measurement reads is
//! the scan as it came in, and the measurement is the same whatever
//! the frame's look is. A frame that fails to develop is skipped,
//! and logged, not hidden: a roll measurement should not fail
//! because one frame of thirty-six is corrupt, and a frame that
//! did not develop must not silently count as a frame that did.
//!
//! A base laid by a roll is not a sampled base ([`sampled_base`]):
//! re-measuring a roll estimates each frame again from its own
//! picture, rather than feeding the last measurement's answer back
//! into the next one.

use std::path::Path;

use greycard_core::develop::negative::auto_color_balance;
use greycard_core::develop::negative::median_balance;
use greycard_core::develop::roll::{self, RollFrame, RollMeasurement};
use greycard_edit::{BaseSource, Edit};

use crate::reduced::{self, Why};

/// The edit a frame is measured under: its own, with the conversion
/// and everything after the working picture off, so the picture the
/// measurement reads is the scan as it came in.
pub fn measurement_edit(edit: &Edit) -> Edit {
    let mut measured = edit.clone();
    measured.negative.enabled = false;
    measured.lens.enabled = false;
    measured.detail.enabled = false;
    measured.sharpen.enabled = false;
    measured.retouch.enabled = false;
    measured
}

/// One frame of the roll, to measure: its path, its edit, and
/// whether it is in the measurement.
pub struct RollFrameInput<'a> {
    pub path: &'a Path,
    pub edit: &'a Edit,
    pub included: bool,
}

/// The base a frame measures with: its sampled or typed base where
/// it has one, else none, so the frame measures its 99th-percentile
/// estimate. A base laid by a roll is not a sampled base: it is the
/// last measurement's answer, and feeding it back into the next
/// measurement would return the old answer exactly, so re-measuring
/// a roll would be a no-op. The frame's own sampled base is lost
/// when a roll is laid on it ([`greycard_edit::Negative::apply_roll`]
/// overwrites it), so a re-measurement estimates that frame too
/// until the frame's own sampled base is kept beside the roll's.
fn sampled_base(edit: &Edit) -> Option<[f32; 3]> {
    match edit.negative.base_source.known() {
        BaseSource::Fallback | BaseSource::Roll => None,
        _ => Some(edit.negative.base),
    }
}

/// One frame measured: the picture the conversion would read,
/// developed under the measurement edit, its sampled base where the
/// frame has one, and its auto points.
pub fn measure_frame(
    path: &Path,
    edit: &Edit,
    turn: u8,
    lenses: Option<&greycard_lens::Database>,
) -> Result<RollFrame, Why> {
    let image = reduced::picture_before_negative(path, &measurement_edit(edit), turn, lenses)?;
    Ok(roll::measure_frame(&image, sampled_base(edit), true))
}

/// One frame's auto color: the per-channel balance, in stops, that
/// brings its midtones to neutral, measured on the picture the
/// conversion would read, under its sampled base where it has one,
/// else its base estimate. A frame that fails to develop is an
/// error, not a zero: a zero would read as a measured neutral and
/// pull the roll's median toward it.
pub fn auto_color_frame(
    path: &Path,
    edit: &Edit,
    turn: u8,
    lenses: Option<&greycard_lens::Database>,
) -> Result<[f32; 3], Why> {
    let image = reduced::picture_before_negative(path, &measurement_edit(edit), turn, lenses)?;
    let frame = roll::measure_frame(&image, sampled_base(edit), true);
    Ok(auto_color_balance(&image, frame.base))
}

/// The roll's auto color: the per-channel median of the included
/// frames' balances, so one frame's balance does not set the roll.
/// A frame left out is not developed at all. A frame that fails to
/// develop is skipped, and logged. An empty roll, or one whose
/// frames all failed, is None.
pub fn auto_color_roll(
    frames: &[RollFrameInput<'_>],
    turn: u8,
    lenses: Option<&greycard_lens::Database>,
) -> Option<[f32; 3]> {
    let mut balances = Vec::new();
    for frame in frames {
        if !frame.included {
            continue;
        }
        match auto_color_frame(frame.path, frame.edit, turn, lenses) {
            Ok(balance) => balances.push(balance),
            Err(why) => log::warn!("the auto color skips {}: {why}", frame.path.display()),
        }
    }
    if balances.is_empty() {
        return None;
    }
    Some(median_balance(&balances))
}

/// The roll measured: each included frame developed and measured,
/// the trimmed median of the frames that made it. A frame left out
/// is not developed at all. A frame that fails to develop is
/// skipped, and logged. An empty roll, or one whose frames all
/// failed, is None.
pub fn measure_roll(
    frames: &[RollFrameInput<'_>],
    turn: u8,
    lenses: Option<&greycard_lens::Database>,
) -> Option<RollMeasurement> {
    let mut measured = Vec::new();
    for frame in frames {
        if !frame.included {
            continue;
        }
        match measure_frame(frame.path, frame.edit, turn, lenses) {
            Ok(measured_frame) => measured.push(measured_frame),
            Err(why) => log::warn!("the roll measurement skips {}: {why}", frame.path.display()),
        }
    }
    roll::measure_roll(&measured)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The measurement edit turns the conversion and everything
    /// after the working picture off, and leaves the rest alone.
    #[test]
    fn the_measurement_edit_turns_the_conversion_and_the_look_off() {
        let mut edit = Edit::default();
        edit.negative.enabled = true;
        edit.lens.enabled = true;
        edit.detail.enabled = true;
        edit.sharpen.enabled = true;
        edit.retouch.enabled = true;
        edit.light.exposure = 1.0;
        let measured = measurement_edit(&edit);
        assert!(!measured.negative.enabled);
        assert!(!measured.lens.enabled);
        assert!(!measured.detail.enabled);
        assert!(!measured.sharpen.enabled);
        assert!(!measured.retouch.enabled);
        assert_eq!(measured.light.exposure, 1.0, "the look is the frame's own");
        assert_eq!(measured.negative.film_type, edit.negative.film_type);
    }

    /// Auto color on a tinted flat frame: the balance it measures
    /// points the warm way, red up and blue down, and the roll's
    /// median of two frames sits between them, with a frame left
    /// out not in it at all.
    #[test]
    fn auto_color_measures_a_frame_and_medians_a_roll() {
        let dir = crate::testing::scratch_dir("auto-color");
        // A flat TIFF, warm in transmittance, under a neutral
        // sampled base: red reads thin against the base and blue
        // dense, so the balance lifts red and holds blue back.
        let tinted = |name: &str, levels: [f32; 3]| {
            let path = dir.join(name);
            crate::testing::tiff16(&path, 96, 64, levels);
            let mut edit = Edit::for_picture();
            edit.negative.base = [0.5; 3];
            edit.negative.base_source = BaseSource::Sampled;
            (path, edit)
        };
        let warm = tinted("warm.tif", [0.75, 0.55, 0.35]);
        let balance = auto_color_frame(&warm.0, &warm.1, 0, None).expect("it measures");
        assert!(balance.iter().all(|b| b.is_finite()), "{balance:?}");
        assert!(balance[0] > 0.2, "red lifts: {balance:?}");
        assert!(balance[2] < -0.2, "blue holds back: {balance:?}");
        assert!(balance[1].abs() < 0.2, "green near the middle: {balance:?}");
        // A second frame, cool the other way, and the roll's
        // median is the mean of the two balances.
        let cool = tinted("cool.tif", [0.35, 0.55, 0.75]);
        let cool_balance = auto_color_frame(&cool.0, &cool.1, 0, None).expect("it measures");
        let inputs = vec![
            RollFrameInput {
                path: &warm.0,
                edit: &warm.1,
                included: true,
            },
            RollFrameInput {
                path: &cool.0,
                edit: &cool.1,
                included: true,
            },
        ];
        let roll = auto_color_roll(&inputs, 0, None).expect("two frames median");
        for c in 0..3 {
            assert!(
                (roll[c] - (balance[c] + cool_balance[c]) / 2.0).abs() < 1e-6,
                "{roll:?} against {balance:?} and {cool_balance:?}"
            );
        }
        // The cool frame left out: the roll is the warm frame's
        // own balance.
        let inputs = vec![
            RollFrameInput {
                path: &warm.0,
                edit: &warm.1,
                included: true,
            },
            RollFrameInput {
                path: &cool.0,
                edit: &cool.1,
                included: false,
            },
        ];
        assert_eq!(auto_color_roll(&inputs, 0, None), Some(balance));
        // Nothing in: nothing out.
        let inputs = vec![RollFrameInput {
            path: &cool.0,
            edit: &cool.1,
            included: false,
        }];
        assert_eq!(auto_color_roll(&inputs, 0, None), None);
        greycard_core::testing::remove_dir_retry(&dir);
    }

    /// A frame with no sampled base measures with the estimate, and
    /// a frame with one measures with it; a frame whose base came
    /// from a roll measures with the estimate too, so re-measuring
    /// a roll does not feed the last measurement back in.
    #[test]
    fn a_frame_without_a_sampled_base_measures_with_the_estimate() {
        let mut edit = Edit::default();
        edit.negative.base_source = BaseSource::Fallback;
        assert_eq!(sampled_base(&edit), None);
        edit.negative.base_source = BaseSource::Sampled;
        edit.negative.base = [0.7, 0.4, 0.25];
        assert_eq!(sampled_base(&edit), Some([0.7, 0.4, 0.25]));
        edit.negative.base_source = BaseSource::Manual;
        assert_eq!(sampled_base(&edit), Some([0.7, 0.4, 0.25]));
        // A base laid by a roll is not a sampled base, even though
        // the stored base is the roll's: the next measurement
        // estimates the frame again.
        edit.negative.base_source = BaseSource::Roll;
        edit.negative.base = [0.78, 0.49, 0.29];
        assert_eq!(sampled_base(&edit), None);
    }

    /// The roll's inputs over `frames` with `edits` in their place.
    fn roll_inputs<'a>(
        frames: &'a [(std::path::PathBuf, Edit)],
        edits: &'a [Edit],
    ) -> Vec<RollFrameInput<'a>> {
        frames
            .iter()
            .zip(edits)
            .map(|((path, _), edit)| RollFrameInput {
                path,
                edit,
                included: true,
            })
            .collect()
    }

    /// Three flat TIFF frames at distinct levels, with a picture
    /// edit each, for the roll tests below.
    fn tiff_roll(dir: &std::path::Path) -> Vec<(std::path::PathBuf, Edit)> {
        [0.35f32, 0.55, 0.75]
            .into_iter()
            .enumerate()
            .map(|(i, level)| {
                let path = dir.join(format!("frame{i}.tif"));
                crate::testing::tiff16(&path, 96, 64, [level; 3]);
                (path, Edit::for_picture())
            })
            .collect()
    }

    /// A roll over fixture frames: three TIFF pictures and a pano
    /// file, each measured, the trimmed median of the four. This is
    /// the test that would have caught the picture panic: a TIFF
    /// picture has no working-space move to truncate at.
    #[test]
    fn a_roll_over_fixture_frames_measures() {
        let dir = crate::testing::scratch_dir("roll-fixtures");
        let mut frames = tiff_roll(&dir);
        let pano = dir.join("frame-pano.dng");
        crate::testing::pano_dng(&pano, 96, 64);
        frames.push((pano, Edit::default()));
        let inputs: Vec<RollFrameInput<'_>> = frames
            .iter()
            .map(|(path, edit)| RollFrameInput {
                path,
                edit,
                included: true,
            })
            .collect();
        let measured = measure_roll(&inputs, 0, None).expect("four frames measure");
        assert_eq!(measured.frames, 4);
        assert!(
            measured.base.iter().all(|v| v.is_finite() && *v > 0.0),
            "{:?}",
            measured.base
        );
        greycard_core::testing::remove_dir_retry(&dir);
    }

    /// Re-measuring a roll moves it: measure three TIFF frames, lay
    /// the measurement, change the middle frame's sampled base, and
    /// measure again. Before the fix the laid base fed back in as a
    /// sampled base, and the trimmed median returned the old base
    /// exactly; now the laid frames estimate again, and the changed
    /// frame's new sampled base moves the median to the high
    /// frame's estimate.
    #[test]
    fn re_measuring_a_roll_moves_it() {
        let dir = crate::testing::scratch_dir("roll-remeasure");
        let frames = tiff_roll(&dir);
        let edits: Vec<Edit> = frames.iter().map(|(_, e)| e.clone()).collect();
        // Each frame's own estimate, to name the medians by.
        let estimates: Vec<[f32; 3]> = frames
            .iter()
            .map(|(path, edit)| {
                measure_frame(path, edit, 0, None)
                    .expect("a frame measures")
                    .base
            })
            .collect();
        assert!(
            estimates[0][0] < estimates[1][0] && estimates[1][0] < estimates[2][0],
            "{estimates:?}"
        );
        let first =
            measure_roll(&roll_inputs(&frames, &edits), 0, None).expect("three frames measure");
        assert_eq!(first.base, estimates[1], "the median of the three");
        // Lay it, as the sheet does, and change the middle frame's
        // sampled base to above the high frame's estimate.
        let mut laid: Vec<Edit> = edits.clone();
        for edit in &mut laid {
            edit.negative.apply_roll(&first);
        }
        laid[1].negative.base_source = BaseSource::Sampled;
        laid[1].negative.base = estimates[2].map(|v| v + 0.1);
        let second =
            measure_roll(&roll_inputs(&frames, &laid), 0, None).expect("three frames re-measure");
        assert_eq!(
            second.base, estimates[2],
            "the median moved to the high frame's estimate: {first:?} then {second:?}"
        );
        assert_ne!(second.base, first.base);
        greycard_core::testing::remove_dir_retry(&dir);
    }
}
