//! The frame's brightness against the camera's, in stops.
//!
//! The camera's JPEG sits at its own exposure per scene. Solved per
//! frame and applied through the Exposure slider before the shared
//! table is fitted, the look carries the style and the brightness
//! stays where the user can see it.

use crate::color::{decode3, luminance};
use crate::pairs::Pairs;

/// The median over the kept blocks of `log2(camera / develop)` in
/// linear luminance: positive when the camera is brighter. `None`
/// when there are no blocks.
pub fn offset_stops(pairs: &Pairs) -> Option<f32> {
    let mut ratios: Vec<f32> = pairs
        .pairs
        .iter()
        .map(|p| {
            let r = luminance(decode3(p.render)).max(1e-6);
            let j = luminance(decode3(p.jpeg)).max(1e-6);
            (j / r).log2()
        })
        .collect();
    if ratios.is_empty() {
        return None;
    }
    ratios.sort_by(f32::total_cmp);
    let n = ratios.len();
    Some(if n % 2 == 1 {
        ratios[n / 2]
    } else {
        (ratios[n / 2 - 1] + ratios[n / 2]) / 2.0
    })
}

/// Blocks a step of the develop's luminance needs for [`Shared`] to
/// hold a point there, and blocks a frame needs inside the relation's
/// reach to be read against it.
pub const SHARED_MIN: usize = 30;
/// The width of a step of [`Shared`], in stops of the develop's
/// luminance, and where the steps start.
const STEP: f32 = 0.25;
const FLOOR: f32 = -12.0;

fn log_luminance(encoded: [f32; 3]) -> f32 {
    luminance(decode3(encoded)).max(1e-6).log2()
}

/// A group's one relation between the develop's luminance and the
/// camera's, both in stops: the median of the camera's over every
/// frame's blocks at each step of the develop's, held rising.
///
/// [`offset_stops`] puts a frame where the median of its own blocks'
/// ratio is zero. Where the camera's curve and the develop's differ in
/// shape that ratio depends on how bright a block is, so the median
/// lands wherever the frame's blocks sit, and a dark frame and a
/// bright one of the same style are put at different exposures with
/// nothing different about them. Read against the group's relation
/// ([`Shared::residual_stops`]) a block is compared with what the
/// group's other blocks of its own brightness came to, and what is
/// left is the frame's own distance from the group.
#[derive(Debug, Clone, PartialEq)]
pub struct Shared {
    /// The develop's luminance at each step that had the blocks, and
    /// the camera's there, in stops.
    develop: Vec<f32>,
    camera: Vec<f32>,
}

impl Shared {
    /// The relation over `frames`, or `None` when fewer than two steps
    /// hold [`SHARED_MIN`] blocks.
    pub fn of<'a>(frames: impl Iterator<Item = &'a Pairs>) -> Option<Shared> {
        let steps = (-FLOOR / STEP) as usize + 1;
        let mut by_step: Vec<(Vec<f32>, Vec<f32>)> = vec![Default::default(); steps];
        for pairs in frames {
            for p in &pairs.pairs {
                let (r, j) = (log_luminance(p.render), log_luminance(p.jpeg));
                let k = (((r - FLOOR) / STEP).max(0.0) as usize).min(steps - 1);
                by_step[k].0.push(r);
                by_step[k].1.push(j);
            }
        }
        let (mut develop, mut camera) = (Vec::new(), Vec::new());
        for (mut r, mut j) in by_step {
            if r.len() < SHARED_MIN {
                continue;
            }
            let at = median(&mut j);
            develop.push(median(&mut r));
            camera.push(camera.last().map_or(at, |&below: &f32| at.max(below)));
        }
        (develop.len() >= 2).then_some(Shared { develop, camera })
    }

    /// The camera's luminance the group gives a block the develop put
    /// at `develop`, both in stops; `None` outside the steps it holds.
    pub fn at(&self, develop: f32) -> Option<f32> {
        let n = self.develop.len();
        if develop < self.develop[0] || develop > self.develop[n - 1] {
            return None;
        }
        let k = self
            .develop
            .partition_point(|&d| d <= develop)
            .clamp(1, n - 1);
        let (a, b) = (self.develop[k - 1], self.develop[k]);
        let t = if b > a { (develop - a) / (b - a) } else { 0.0 };
        Some(self.camera[k - 1] + t * (self.camera[k] - self.camera[k - 1]))
    }

    /// How far `pairs` sit from the relation: the median over the
    /// blocks inside its reach of the camera's luminance less what the
    /// group gives the develop's, in stops, positive where the camera
    /// is brighter than the group's. `None` with fewer than
    /// [`SHARED_MIN`] blocks inside.
    pub fn residual_stops(&self, pairs: &Pairs) -> Option<f32> {
        let mut off: Vec<f32> = pairs
            .pairs
            .iter()
            .filter_map(|p| Some(log_luminance(p.jpeg) - self.at(log_luminance(p.render))?))
            .collect();
        (off.len() >= SHARED_MIN).then(|| median(&mut off))
    }
}

fn median(v: &mut [f32]) -> f32 {
    v.sort_by(f32::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::encode3;
    use crate::pairs::Pair;

    #[test]
    fn a_camera_one_stop_darker_reads_minus_one() {
        let pairs = Pairs {
            pairs: (0..5)
                .map(|i| {
                    let lin = 0.1 + 0.1 * i as f32;
                    Pair {
                        render: encode3([lin; 3]),
                        jpeg: encode3([lin / 2.0; 3]),
                        row: 0,
                        col: i,
                    }
                })
                .collect(),
            rows: 1,
            cols: 5,
            total: 5,
        };
        let off = offset_stops(&pairs).unwrap();
        assert!((off + 1.0).abs() < 1e-3, "{off}");
    }

    #[test]
    fn no_blocks_is_no_offset() {
        let pairs = Pairs {
            pairs: vec![],
            rows: 0,
            cols: 0,
            total: 0,
        };
        assert_eq!(offset_stops(&pairs), None);
    }

    /// Frames of one style whose camera curve is steeper than the
    /// develop's: every frame sits on one relation, yet the median of
    /// a dark frame's own ratio and a bright frame's differ by stops.
    /// Read against the group's relation both are at zero, and a frame
    /// the camera made a stop darker reads a stop under it.
    fn frame(lo: f32, hi: f32, camera_gain: f32) -> Pairs {
        let pairs = (0..200)
            .map(|i| {
                let lin = lo + (hi - lo) * i as f32 / 199.0;
                Pair {
                    render: encode3([lin; 3]),
                    // The camera's curve: twice the develop's contrast
                    // about 0.18.
                    jpeg: encode3([(0.18 * (lin / 0.18).powf(2.0) * camera_gain).min(1.0); 3]),
                    row: 0,
                    col: i,
                }
            })
            .collect();
        Pairs {
            pairs,
            rows: 1,
            cols: 200,
            total: 200,
        }
    }

    #[test]
    fn a_frame_s_own_median_follows_its_tone_and_the_group_s_relation_does_not() {
        let (dark, bright) = (frame(0.02, 0.2, 1.0), frame(0.1, 0.6, 1.0));
        let own = (offset_stops(&dark).unwrap(), offset_stops(&bright).unwrap());
        assert!(own.1 - own.0 > 1.0, "{own:?}");
        let group = [frame(0.02, 0.2, 1.0), frame(0.05, 0.4, 1.0), bright.clone()];
        let shared = Shared::of(group.iter().chain([&dark])).unwrap();
        for f in [&dark, &bright] {
            let r = shared.residual_stops(f).unwrap();
            assert!(r.abs() < 0.05, "{r}");
        }
        let darker = shared.residual_stops(&frame(0.05, 0.4, 0.5)).unwrap();
        assert!((darker + 1.0).abs() < 0.1, "{darker}");
    }

    #[test]
    fn a_relation_needs_blocks_and_reads_only_inside_its_reach() {
        let few = Pairs {
            pairs: frame(0.1, 0.2, 1.0).pairs[..10].to_vec(),
            rows: 1,
            cols: 10,
            total: 10,
        };
        assert_eq!(Shared::of([&few].into_iter()), None);
        let shared = Shared::of([&frame(0.1, 0.3, 1.0)].into_iter()).unwrap();
        assert_eq!(shared.residual_stops(&frame(0.5, 0.9, 1.0)), None);
    }
}
