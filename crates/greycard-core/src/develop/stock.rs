//! A film stock's curve: a gentle per-channel adjustment applied
//! after the neutral negative conversion, in positive linear space.
//!
//! A stock curve is not a look and not a LUT. It nudges a neutral
//! conversion toward a named stock, and it does not change the base,
//! the black and white points, or the exposure: those stay as
//! measured, and the curve runs after the mapping that sets them
//! ([`super::negative::negative`], step 7 of the spec's section 5.3).
//!
//! The file format is defined in the spec's section 7.2 and parsed
//! in `greycard-edit-io`'s stock store: one JSON file per stock, a
//! name, an integer version, a film type, per-channel `[input,
//! output]` points in positive linear space 0 to 1, monotone, 5 to
//! 33 points. This module holds the resolved form: the file's
//! points resampled onto a uniform grid, so the CPU reference, the
//! GPU twin, and the develop key all carry the same numbers. The
//! grid is 17 points a channel, an input step of 1/16: fine enough
//! that a gentle curve resamples onto it with linear interpolation
//! to well under a percent, and small enough to ride in the GPU
//! uniform beside the conversion's other numbers.
//!
//! An edit names a stock and a version, and renders with the curve
//! of that version if it is still present. A later curve version
//! must not silently move an old edit: the engine resolves by name
//! and version together, and an old edit keeps its version number.
//! A stock that is gone renders neutral, with the message the
//! store builds, and does not fail to open.

/// The curve grid's points per channel: inputs 0, 1/16, ..., 1.
pub const GRID_POINTS: usize = 17;

/// The grid's input step: 1/16.
pub const GRID_STEP: f32 = 1.0 / (GRID_POINTS as f32 - 1.0);

/// The fewest points a stock file may carry per channel.
pub const MIN_FILE_POINTS: usize = 5;

/// The most points a stock file may carry per channel.
pub const MAX_FILE_POINTS: usize = 33;

/// A stock curve, resolved: per channel, the output at the uniform
/// grid's inputs, 0 to 1 in steps of 1/16. `Copy`, so it rides in
/// [`super::negative::NegativeOptions`] beside the other numbers,
/// and the GPU twin reads the same grid from its uniform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StockCurve {
    /// The output at each grid input, per channel: `points[c][i]`
    /// is the output for input `i / 16` in channel `c`.
    pub points: [[f32; GRID_POINTS]; 3],
}

impl Default for StockCurve {
    fn default() -> Self {
        Self::identity()
    }
}

impl StockCurve {
    /// The curve that changes nothing: the identity, output equal
    /// to input at every grid point. What a black and white stock
    /// ships while its color is already neutral, and what a
    /// conversion runs with when no stock is named.
    pub fn identity() -> Self {
        let mut points = [[0.0; GRID_POINTS]; 3];
        for channel in points.iter_mut() {
            for (i, v) in channel.iter_mut().enumerate() {
                *v = i as f32 * GRID_STEP;
            }
        }
        Self { points }
    }

    /// Whether this curve changes nothing: every grid point equal
    /// to its input, within f32 rounding.
    pub fn is_identity(&self) -> bool {
        self.points.iter().flatten().enumerate().all(|(k, v)| {
            let i = k % GRID_POINTS;
            (v - i as f32 * GRID_STEP).abs() < 1e-6
        })
    }

    /// The curve at `x` in channel `c`, linear between grid
    /// points, clamped to the grid's ends. `x` outside 0 to 1
    /// reads the nearest end, so a positive already clamped to
    /// 0..1 by the mapping never leaves the table.
    pub fn sample(&self, channel: usize, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0) * (GRID_POINTS as f32 - 1.0);
        let i = (x.floor() as usize).min(GRID_POINTS - 2);
        let f = x - i as f32;
        let points = self.points[channel % 3];
        points[i] * (1.0 - f) + points[i + 1] * f
    }

    /// The curve with its three channels averaged into one: what a
    /// black and white conversion runs with, so a stock curve
    /// cannot put a color cast on a mono picture. A mono stock's
    /// file already carries the same points on all three channels
    /// (the store refuses one that does not), so the mean is the
    /// file's own curve; a color stock laid on a mono frame takes
    /// its mean instead of one channel's curve.
    pub fn mono(&self) -> Self {
        let mut points = [[0.0; GRID_POINTS]; 3];
        for i in 0..GRID_POINTS {
            let mean = (self.points[0][i] + self.points[1][i] + self.points[2][i]) / 3.0;
            points[0][i] = mean;
            points[1][i] = mean;
            points[2][i] = mean;
        }
        Self { points }
    }

    /// The grid of a file's points: per channel, 5 to 33 `[input,
    /// output]` pairs in positive linear space. The points must
    /// start at input 0.0 and end at 1.0, rise strictly in input,
    /// stay in 0 to 1, and never fall in output: a curve that falls
    /// would invert tones it should only nudge, and a curve that
    /// does not span 0 to 1 has no answer at the ends. The ends
    /// are pinned in output too: 0.0 out at input 0.0, 1.0 out at
    /// input 1.0, so no curve can lift black or drop white, which
    /// would move the black and white points the curve must not
    /// touch. Resampling is linear between the file's points,
    /// flat past neither end because there is no past either end.
    /// The error names the channel and the fault, so a bad stock
    /// file says what is wrong with it instead of silently
    /// rendering neutral.
    pub fn from_points(points: &[Vec<[f32; 2]>; 3]) -> Result<Self, String> {
        for (c, channel) in points.iter().enumerate() {
            let name = ["red", "green", "blue"][c];
            if channel.len() < MIN_FILE_POINTS || channel.len() > MAX_FILE_POINTS {
                return Err(format!(
                    "{name}: {} points, need {MIN_FILE_POINTS} to {MAX_FILE_POINTS}",
                    channel.len()
                ));
            }
            if channel.first().is_none_or(|p| p[0] != 0.0) {
                return Err(format!("{name}: the first point must be at input 0.0"));
            }
            if channel.first().is_none_or(|p| p[1] != 0.0) {
                return Err(format!(
                    "{name}: the first point must hold black, output 0.0"
                ));
            }
            if channel.last().is_none_or(|p| p[0] != 1.0) {
                return Err(format!("{name}: the last point must be at input 1.0"));
            }
            if channel.last().is_none_or(|p| p[1] != 1.0) {
                return Err(format!(
                    "{name}: the last point must hold white, output 1.0"
                ));
            }
            for w in channel.windows(2) {
                let ([in0, out0], [in1, out1]) = (w[0], w[1]);
                if !(0.0..=1.0).contains(&in0) || !(0.0..=1.0).contains(&in1) {
                    return Err(format!("{name}: inputs must be in 0 to 1"));
                }
                if in1 <= in0 {
                    return Err(format!("{name}: inputs must rise, {in0} then {in1}"));
                }
                if !(0.0..=1.0).contains(&out0) || !(0.0..=1.0).contains(&out1) {
                    return Err(format!("{name}: outputs must be in 0 to 1"));
                }
                if out1 < out0 {
                    return Err(format!("{name}: outputs must not fall, {out0} then {out1}"));
                }
            }
        }
        let mut grid = [[0.0; GRID_POINTS]; 3];
        for (channel, grid_channel) in points.iter().zip(grid.iter_mut()) {
            for (i, v) in grid_channel.iter_mut().enumerate() {
                *v = sample_points(channel, i as f32 * GRID_STEP);
            }
        }
        Ok(Self { points: grid })
    }
}

/// One file channel's output at `x`, linear between its points.
/// `x` is on the grid, so it is inside 0 to 1 and inside the
/// file's span, and the scan below always finds its segment.
fn sample_points(channel: &[[f32; 2]], x: f32) -> f32 {
    for w in channel.windows(2) {
        let ([in0, out0], [in1, out1]) = (w[0], w[1]);
        if x >= in0 && x <= in1 {
            let f = if in1 > in0 {
                (x - in0) / (in1 - in0)
            } else {
                0.0
            };
            return out0 * (1.0 - f) + out1 * f;
        }
    }
    channel.last().map(|p| p[1]).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Five points a channel, the identity through them.
    fn identity_points() -> [Vec<[f32; 2]>; 3] {
        let channel: Vec<[f32; 2]> = [0.0, 0.25, 0.5, 0.75, 1.0].map(|v| [v, v]).into();
        [channel.clone(), channel.clone(), channel]
    }

    #[test]
    fn the_identity_is_the_identity() {
        let curve = StockCurve::identity();
        assert!(curve.is_identity());
        for c in 0..3 {
            for i in 0..GRID_POINTS {
                assert_eq!(curve.points[c][i], i as f32 * GRID_STEP);
                assert!(
                    (curve.sample(c, i as f32 * GRID_STEP) - i as f32 * GRID_STEP).abs() < 1e-6
                );
            }
        }
        assert_eq!(curve.sample(0, 0.5), 0.5);
        assert_eq!(curve.sample(1, 0.0), 0.0);
        assert_eq!(curve.sample(2, 1.0), 1.0);
        // Past the ends it reads the ends.
        assert_eq!(curve.sample(0, -0.5), 0.0);
        assert_eq!(curve.sample(0, 2.0), 1.0);
    }

    #[test]
    fn a_curve_samples_between_its_grid_points() {
        // A curve that lifts the shadows: output 0.2 at input 0,
        // identity from 0.5 on, straight between.
        let mut curve = StockCurve::identity();
        for (i, v) in curve.points[0].iter_mut().take(9).enumerate() {
            *v = 0.2 + (i as f32 * GRID_STEP) * (0.5 - 0.2) / 0.5;
        }
        assert!((curve.sample(0, 0.0) - 0.2).abs() < 1e-6);
        assert!((curve.sample(0, 0.25) - 0.35).abs() < 1e-6);
        assert!((curve.sample(0, 0.5) - 0.5).abs() < 1e-6);
        // The other channels are untouched.
        assert_eq!(curve.sample(1, 0.25), 0.25);
        assert!(!curve.is_identity());
    }

    #[test]
    fn file_points_resample_onto_the_grid() {
        // Five points, red lifted by 0.1 at the quarter and the
        // half, identity elsewhere: the grid's 0.25 and 0.5 read
        // the lift, and 0.375 reads halfway between the lift at
        // 0.25 and the identity at 0.5... the file's segment from
        // [0.25, 0.35] to [0.5, 0.5] gives 0.425 at 0.375.
        let mut points = identity_points();
        points[0][1] = [0.25, 0.35];
        points[0][2] = [0.5, 0.6];
        let curve = StockCurve::from_points(&points).expect("it resamples");
        assert!((curve.sample(0, 0.25) - 0.35).abs() < 1e-6);
        assert!((curve.sample(0, 0.5) - 0.6).abs() < 1e-6);
        assert!((curve.sample(0, 0.375) - 0.475).abs() < 1e-6);
        assert_eq!(curve.sample(1, 0.25), 0.25, "green is untouched");
    }

    #[test]
    fn a_bad_file_says_what_is_wrong_with_it() {
        let mut points = identity_points();
        points[0].truncate(4);
        assert!(StockCurve::from_points(&points).is_err(), "too few points");
        let mut points = identity_points();
        points[1][0] = [0.1, 0.1];
        let err = StockCurve::from_points(&points).unwrap_err();
        assert!(err.contains("green") && err.contains("0.0"), "{err}");
        let mut points = identity_points();
        points[2][4] = [0.9, 0.9];
        assert!(StockCurve::from_points(&points).is_err(), "must end at 1.0");
        let mut points = identity_points();
        points[0][2] = [0.5, 0.2];
        let err = StockCurve::from_points(&points).unwrap_err();
        assert!(err.contains("red") && err.contains("fall"), "{err}");
        let mut points = identity_points();
        points[0][2] = [0.25, 0.5];
        assert!(
            StockCurve::from_points(&points).is_err(),
            "inputs must rise"
        );
        let mut points = identity_points();
        points[0][2] = [0.5, 1.5];
        assert!(
            StockCurve::from_points(&points).is_err(),
            "outputs in 0 to 1"
        );
        let mut points = identity_points();
        points[0][0] = [0.0, 0.2];
        let err = StockCurve::from_points(&points).unwrap_err();
        assert!(err.contains("red") && err.contains("black"), "{err}");
        let mut points = identity_points();
        points[2][4] = [1.0, 0.8];
        let err = StockCurve::from_points(&points).unwrap_err();
        assert!(err.contains("blue") && err.contains("white"), "{err}");
    }

    #[test]
    fn the_mono_curve_is_the_channels_mean() {
        let mut curve = StockCurve::identity();
        curve.points[0][8] = 0.6;
        curve.points[1][8] = 0.5;
        curve.points[2][8] = 0.4;
        let mono = curve.mono();
        assert_eq!(mono.points[0][8], 0.5);
        assert_eq!(mono.points[1][8], 0.5);
        assert_eq!(mono.points[2][8], 0.5);
        assert_eq!(mono.points[0][0], mono.points[1][0]);
        assert_eq!(mono.points[1][0], mono.points[2][0]);
        // And the identity's mean is the identity.
        assert!(StockCurve::identity().mono().is_identity());
    }
}
