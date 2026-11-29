//! A roll's measurement for the Negative conversion: one base and
//! one pair of black and white points for the whole roll, so frames
//! match each other and a dark frame stays dark instead of being
//! pulled to look like the rest.
//!
//! The measurement is a trimmed median across the roll, per channel:
//! each frame contributes its own base and its own auto black and
//! white points, the lowest and highest quarters are cut, and the
//! median of what is left is the roll's. A single tinted or fogged
//! frame follows the roll; it does not pull the roll to itself.
//! Frames the user marks "leave out of measurement" are excluded
//! from the median, but still convert with the roll base applied to
//! them: exclusion is from the measurement, not from the roll.
//!
//! A frame's own numbers come from [`measure_frame`], on the working
//! picture as the Negative stage would read it (the scan in linear
//! working space, the conversion off): its base is the sampled base
//! where the frame has one, else the 99th percentile of its
//! transmittance, and its black and white points are the frame's
//! auto points ([`super::negative::auto_points`]).
//!
//! The base estimate's percentile is a compromise, and the note says
//! so. Clear film is the brightest thing in the scan, so a high
//! percentile of transmittance lands in it wherever the frame holds
//! a decent border; a frame with almost no border in frame reads its
//! brightest scene content instead, and is wrong. That wrong frame is
//! what the trimmed median is for: it is an outlier among frames
//! that do hold a border, and the trim cuts it. A roll of frames
//! with no border at all has no base to measure, and the fallback is
//! what it converts with; the measurement says so by returning the
//! fallback's numbers, not by inventing a base.

use crate::develop::negative::auto_points;
use crate::image::WorkingImage;

/// How much of each end the trimmed median cuts: a quarter of the
/// frames at each end. On a roll of 36 that leaves the middle 18;
/// on fewer than four frames nothing is cut, and the median is the
/// plain one.
pub const TRIM_FRACTION: f32 = 0.25;

/// The transmittance percentile a frame's base is estimated at when
/// it has no sampled base: the 99th. Clear film is the brightest
/// thing in the scan, and a border is usually more than one percent
/// of the frame, so the 99th percentile lands in clear film; the
/// panel shining through a sprocket hole is brighter still, but it
/// is far less than one percent of a frame, so it lands above the
/// percentile and does not set the estimate.
pub const BASE_ESTIMATE_PERCENTILE: f32 = 0.99;

/// The transmittance histogram's bins for the base estimate: 0.001
/// of transmittance over 0 to 2, past which a pixel counts at the
/// top.
const BASE_HISTOGRAM_BINS: usize = 2000;
const BASE_HISTOGRAM_STEP: f32 = 0.001;

/// One frame's contribution to a roll measurement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RollFrame {
    /// The frame's base, in linear working space, per channel: its
    /// sampled base where it has one, else its estimate.
    pub base: [f32; 3],
    /// The frame's auto black point, in density, per channel.
    pub black: [f32; 3],
    /// The frame's auto white point, in density, per channel.
    pub white: [f32; 3],
    /// Whether the frame is in the measurement: false for a frame
    /// the user left out. A frame left out still converts with the
    /// roll base; it only does not move it.
    pub included: bool,
}

/// What a roll measurement found: the base and the black and white
/// points every frame of the roll converts with, and how many frames
/// were in the measurement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RollMeasurement {
    /// The roll's base, in linear working space, per channel.
    pub base: [f32; 3],
    /// The roll's black point, in density, per channel.
    pub black: [f32; 3],
    /// The roll's white point, in density, per channel.
    pub white: [f32; 3],
    /// How many frames the measurement ran over.
    pub frames: usize,
}

/// The trimmed median of `values`: the lowest and highest quarters
/// cut, the median of what is left. Nothing for no values; the plain
/// median where fewer than four values leave nothing to trim. The
/// median of an even count is the mean of the two middle values, so
/// of two frames it is their mean: a single tinted frame pulls a
/// two-frame roll halfway to itself, and only a longer roll cuts it.
/// Values that are not finite are not measurements, and are left out
/// before the sort, so a NaN never sorts and never panics the
/// comparison; nothing is left when every value is one.
pub fn trimmed_median(values: &[f32]) -> Option<f32> {
    let mut sorted: Vec<f32> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by(|a, b| a.total_cmp(b));
    let trim = (sorted.len() as f32 * TRIM_FRACTION).floor() as usize;
    let kept = &sorted[trim..sorted.len() - trim];
    let mid = kept.len() / 2;
    Some(if kept.len() % 2 == 1 {
        kept[mid]
    } else {
        (kept[mid - 1] + kept[mid]) / 2.0
    })
}

/// The roll's measurement from its frames' own: the trimmed median
/// of each of the base, the black point, and the white point, per
/// channel, over the frames in the measurement. None when no frame
/// is in it, or when a channel's values are all non-finite, so no
/// median is invented for them.
pub fn measure_roll(frames: &[RollFrame]) -> Option<RollMeasurement> {
    let included: Vec<&RollFrame> = frames.iter().filter(|f| f.included).collect();
    if included.is_empty() {
        return None;
    }
    let median = |pick: fn(&RollFrame) -> [f32; 3]| -> Option<[f32; 3]> {
        let mut out = [0.0; 3];
        for (c, slot) in out.iter_mut().enumerate() {
            let values: Vec<f32> = included.iter().map(|f| pick(f)[c]).collect();
            *slot = trimmed_median(&values)?;
        }
        Some(out)
    };
    Some(RollMeasurement {
        base: median(|f| f.base)?,
        black: median(|f| f.black)?,
        white: median(|f| f.white)?,
        frames: included.len(),
    })
}

/// A frame's base estimate from its working picture: the 99th
/// percentile of transmittance per channel. Measured by a histogram,
/// not by sorting the frame.
pub fn base_estimate(image: &WorkingImage) -> [f32; 3] {
    let n = image.width * image.height;
    if n == 0 {
        return [1.0; 3];
    }
    let mut histogram = [[0u32; BASE_HISTOGRAM_BINS]; 3];
    for px in image.pixels() {
        for c in 0..3 {
            let bin = (px[c] / BASE_HISTOGRAM_STEP) as usize;
            histogram[c][bin.min(BASE_HISTOGRAM_BINS - 1)] += 1;
        }
    }
    let at = |channel: usize| -> f32 {
        let want = (BASE_ESTIMATE_PERCENTILE * n as f32).ceil().max(1.0) as u32;
        let mut seen = 0u32;
        for (bin, count) in histogram[channel].iter().enumerate() {
            seen += count;
            if seen >= want {
                return (bin as f32 + 0.5) * BASE_HISTOGRAM_STEP;
            }
        }
        2.0
    };
    [0, 1, 2].map(at)
}

/// One frame's contribution to a roll measurement, from the working
/// picture as the Negative stage would read it: its base is the
/// sampled base where one is given, else the estimate, and its black
/// and white points are the frame's auto points against that base.
/// A frame left out of the measurement is still measured here; the
/// caller sets `included` false, and [`measure_roll`] leaves it out.
pub fn measure_frame(
    image: &WorkingImage,
    sampled_base: Option<[f32; 3]>,
    included: bool,
) -> RollFrame {
    let base = sampled_base.unwrap_or_else(|| base_estimate(image));
    let (black, white) = auto_points(image, base);
    RollFrame {
        base,
        black,
        white,
        included,
    }
}

/// The negative's own base estimate, for the tests' roll frames: a
/// frame whose base is `base` and whose points are `black` and
/// `white`.
#[cfg(test)]
fn frame(base: [f32; 3], black: [f32; 3], white: [f32; 3]) -> RollFrame {
    RollFrame {
        base,
        black,
        white,
        included: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image_of(pixels: &[[f32; 3]]) -> WorkingImage {
        let data: Vec<f32> = pixels.iter().flatten().copied().collect();
        WorkingImage::from_data(pixels.len(), 1, data).expect("a row of pixels")
    }

    #[test]
    fn the_trimmed_median_cuts_both_quarters() {
        // Eight values, 0 to 7: the quarters cut 0, 1 and 6, 7, and
        // the median of 2, 3, 4, 5 is 3.5.
        let values: Vec<f32> = (0..8).map(|i| i as f32).collect();
        assert_eq!(trimmed_median(&values), Some(3.5));
        // Fewer than four: nothing cut, the plain median.
        assert_eq!(trimmed_median(&[1.0, 2.0, 3.0]), Some(2.0));
        assert_eq!(trimmed_median(&[1.0, 2.0]), Some(1.5));
        assert_eq!(trimmed_median(&[5.0]), Some(5.0));
        assert_eq!(trimmed_median(&[]), None);
        // Unsorted in, sorted within.
        assert_eq!(
            trimmed_median(&[7.0, 0.0, 3.0, 5.0, 1.0, 6.0, 2.0, 4.0]),
            Some(3.5)
        );
        // A value that is not finite is not a measurement: it is
        // left out before the sort, never compared, and where every
        // value is one there is no median at all.
        assert_eq!(trimmed_median(&[1.0, f32::NAN, 2.0]), Some(1.5));
        assert_eq!(trimmed_median(&[1.0, f32::INFINITY, 2.0]), Some(1.5));
        assert_eq!(trimmed_median(&[f32::NAN, f32::NAN]), None);
    }

    #[test]
    fn a_two_frame_roll_is_the_mean_of_its_frames() {
        // The trimmed median of two is their mean, so a single
        // tinted frame pulls a two-frame roll halfway to itself:
        // only a longer roll cuts it. The note says so.
        let frames = vec![
            frame([0.80, 0.50, 0.30], [0.05; 3], [1.90; 3]),
            frame([0.90, 0.30, 0.20], [0.15; 3], [2.10; 3]),
        ];
        let measured = measure_roll(&frames).expect("two frames measure");
        assert_eq!(measured.frames, 2);
        assert_eq!(measured.base, [0.85, 0.40, 0.25]);
        assert_eq!(measured.black, [0.10; 3]);
        assert_eq!(measured.white, [2.00; 3]);
        // And a roll whose frames are all non-finite measures
        // nothing, rather than inventing a median for them.
        let nan = vec![frame([f32::NAN; 3], [f32::NAN; 3], [f32::NAN; 3])];
        assert_eq!(measure_roll(&nan), None);
    }

    #[test]
    fn a_single_tinted_frame_does_not_pull_a_roll_of_36() {
        // A roll of 36 frames, all at a Portra base, except one
        // frame shot through a red filter: its base is far redder,
        // its points far apart. The trimmed median is the roll's,
        // not the tinted frame's, and not the mean's either.
        let base = [0.80, 0.50, 0.30];
        let black = [0.05; 3];
        let white = [1.90; 3];
        let mut frames: Vec<RollFrame> = (0..35).map(|_| frame(base, black, white)).collect();
        frames.push(frame(
            [0.95, 0.30, 0.20],
            [0.40, 0.02, 0.01],
            [2.60, 1.20, 1.10],
        ));
        let measured = measure_roll(&frames).expect("36 frames measure");
        assert_eq!(measured.frames, 36);
        assert_eq!(measured.base, base);
        assert_eq!(measured.black, black);
        assert_eq!(measured.white, white);
        // The mean would have moved: red up by (0.95 - 0.80) / 36.
        let mean_red: f32 = frames.iter().map(|f| f.base[0]).sum::<f32>() / 36.0;
        assert!(
            (mean_red - base[0]).abs() > 0.001,
            "the mean moves where the median does not: {mean_red}"
        );
    }

    #[test]
    fn a_frame_left_out_does_not_move_the_roll() {
        // The same roll, the tinted frame left out: the measurement
        // is the roll's, and it is the same measurement as with the
        // tinted frame in it, since the trim already cut it. And a
        // roll of only left-out frames measures nothing.
        let base = [0.80, 0.50, 0.30];
        let mut frames: Vec<RollFrame> =
            (0..35).map(|_| frame(base, [0.05; 3], [1.90; 3])).collect();
        let mut tinted = frame([0.95, 0.30, 0.20], [0.40, 0.02, 0.01], [2.60, 1.20, 1.10]);
        tinted.included = false;
        frames.push(tinted);
        let measured = measure_roll(&frames).expect("35 frames measure");
        assert_eq!(measured.frames, 35);
        assert_eq!(measured.base, base);
        let none: Vec<RollFrame> = frames
            .iter()
            .map(|f| RollFrame {
                included: false,
                ..*f
            })
            .collect();
        assert_eq!(measure_roll(&none), None);
        assert_eq!(measure_roll(&[]), None);
    }

    #[test]
    fn the_roll_points_are_the_median_of_the_frames_points() {
        // Five frames whose black points spread 0.0 to 0.4 and whose
        // white points spread 1.6 to 2.0: the trimmed median of five
        // trims one each end, so the middle three decide.
        let frames: Vec<RollFrame> = (0..5)
            .map(|i| {
                let d = i as f32 * 0.1;
                frame([0.80, 0.50, 0.30], [d; 3], [1.6 + d; 3])
            })
            .collect();
        let measured = measure_roll(&frames).expect("five frames measure");
        assert!(
            (measured.black[0] - 0.2).abs() < 1e-6,
            "{:?}",
            measured.black
        );
        assert!(
            (measured.white[0] - 1.8).abs() < 1e-6,
            "{:?}",
            measured.white
        );
        // A frame that is mostly sky does not pull the white point,
        // and one mostly shadow does not pull the black: both are
        // single frames among many.
        let mut frames: Vec<RollFrame> = (0..11)
            .map(|_| frame([0.80, 0.50, 0.30], [0.05; 3], [1.90; 3]))
            .collect();
        frames.push(frame([0.80, 0.50, 0.30], [0.01; 3], [2.90; 3]));
        frames.push(frame([0.80, 0.50, 0.30], [0.45; 3], [1.10; 3]));
        let measured = measure_roll(&frames).expect("13 frames measure");
        assert_eq!(measured.black, [0.05; 3]);
        assert_eq!(measured.white, [1.90; 3]);
    }

    #[test]
    fn the_base_estimate_is_the_99th_percentile_of_transmittance() {
        // A hundred pixels, 99 of them clear film at 0.5 and one of
        // them panel shining through at 1.8: the estimate is the
        // clear film, not the panel.
        let mut pixels = [[0.5f32; 3]; 100];
        pixels[99] = [1.8; 3];
        let image = image_of(&pixels);
        let base = base_estimate(&image);
        assert!((base[0] - 0.5005).abs() < 0.001, "{base:?}");
        assert!((base[1] - 0.5005).abs() < 0.001, "{base:?}");
        assert!((base[2] - 0.5005).abs() < 0.001, "{base:?}");
        // An empty picture estimates white.
        let empty = WorkingImage::new(0, 0);
        assert_eq!(base_estimate(&empty), [1.0; 3]);
    }

    #[test]
    fn a_frame_measures_its_sampled_base_and_its_auto_points() {
        // A frame of densities spread 0 to 2 over a sampled base:
        // the sampled base is used, not the estimate, and the auto
        // points are the frame's own.
        let base = [0.8, 0.5, 0.3];
        let pixels: Vec<[f32; 3]> = (0..1000)
            .map(|i| {
                let d = 2.0 * i as f32 / 999.0;
                [
                    base[0] * 10f32.powf(-d),
                    base[1] * 10f32.powf(-d),
                    base[2] * 10f32.powf(-d),
                ]
            })
            .collect();
        let image = image_of(&pixels);
        let measured = measure_frame(&image, Some(base), true);
        assert_eq!(measured.base, base);
        assert!(measured.included);
        assert!(
            (measured.black[0] - 0.002).abs() < 0.02,
            "{:?}",
            measured.black
        );
        assert!(
            (measured.white[0] - 1.998).abs() < 0.02,
            "{:?}",
            measured.white
        );
        // Without a sampled base the estimate is used: a frame of
        // clear film at 0.5 with a bright pixel estimates 0.5.
        let mut pixels = [[0.5f32; 3]; 100];
        pixels[99] = [1.8; 3];
        let image = image_of(&pixels);
        let measured = measure_frame(&image, None, true);
        assert!(
            (measured.base[0] - 0.5005).abs() < 0.001,
            "{:?}",
            measured.base
        );
    }

    #[test]
    fn the_roll_measurement_is_per_channel() {
        // Frames whose bases differ per channel in different
        // directions: each channel's median is its own.
        let frames = vec![
            frame([0.70, 0.50, 0.30], [0.0; 3], [2.0; 3]),
            frame([0.80, 0.60, 0.30], [0.0; 3], [2.0; 3]),
            frame([0.90, 0.40, 0.30], [0.0; 3], [2.0; 3]),
        ];
        let measured = measure_roll(&frames).expect("three frames measure");
        assert_eq!(measured.base, [0.80, 0.50, 0.30]);
    }
}
