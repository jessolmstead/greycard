//! Density inversion of a film negative: the CPU reference.
//!
//! A camera scan of a film negative is a picture of transmittance:
//! high where the film is thin (the scene's shadows), low where it
//! is dense (the scene's highlights). The conversion turns that
//! transmittance into density, subtracts the film base's density
//! (which is the orange mask removal, in density space), and maps
//! the result to positive linear light with per-channel black and
//! white points in density. It is not a plain `1 - x` flip: a plain
//! flip leaves the orange mask in the numbers and squashes the
//! bright parts of the photo, because the densest highlights are
//! crowded near zero in the scan and stay crowded near one after
//! the flip, while density inversion spreads each stop the same
//! distance apart.
//!
//! The math, per pixel, per channel, following Open Negative
//! Initiative's density model:
//!
//! ```text
//! density = -log10(max(t, FLOOR))
//! d = density - base_density + (balance + exposure) * 0.3
//! positive = clamp((d - black) / (white - black), 0, 1)
//! positive = stock_curve(positive)          // Phase 3 only, None is neutral
//! ```
//!
//! The sign rule, fixed for the whole feature: density is high
//! where the scene was bright, and the positive rises with density.
//! Adding density brightens that channel in the positive, so a
//! positive balance brightens that channel and a positive exposure
//! brightens the picture. This is the opposite of the darkroom
//! printing direction, where adding filtration holds a channel
//! back.
//!
//! Worked example, base `[0.80, 0.50, 0.30]`, black 0.0, white 2.0,
//! balance and exposure zero. Clear film, `t` equal to the base:
//! density equals base density in every channel, `d` is 0, and the
//! positive is 0. Clear film is unexposed film, the darkest scene
//! there is, so it maps to black, not to white: the film base is
//! the brightest thing the scan can see, but it is not the white
//! point of the positive; the positive white point is the densest
//! scene content. A dense patch, `t = [0.008, 0.005, 0.003]`:
//! densities `[2.10, 2.30, 2.52]`, base densities
//! `[0.10, 0.30, 0.52]`, `d = [2.0, 2.0, 2.0]`, positive
//! `[1.0, 1.0, 1.0]`. A channel brighter than the base gives a
//! negative density, which is correct and is not clamped before the
//! mapping; clamping early would crush the brightest highlights.
//!
//! No `1 - x` step appears here, in the engine, or in the GPU twin
//! when it lands. The GPU twin is checked against this reference,
//! never the other way.

use std::sync::atomic::{AtomicUsize, Ordering};

use rayon::prelude::*;

use crate::image::WorkingImage;

use super::stock::StockCurve;

/// The density a scan can hold: `-log10(transmittance)` past this
/// reads as the ceiling, not as infinity. 4.0 is 10,000 to 1 in
/// transmittance.
pub const DENSITY_CEILING: f32 = 4.0;

/// The pedestal: transmittance at or below this reads as density
/// [`DENSITY_CEILING`]. It is a constant of the pipeline, not a
/// per-frame auto value, so it cannot change the picture when the
/// frame changes.
pub const FLOOR: f32 = 0.0001;

/// One stop, in density: `log10(2)` is 0.301, and the spec's 0.3 is
/// the number the balance and the exposure are scaled by.
pub const DENSITY_PER_STOP: f32 = 0.3;

/// The black point's default, in density, when nothing was ever
/// set: the thinnest scene content, at the base itself.
pub const DEFAULT_BLACK: f32 = 0.0;

/// The white point's default, in density, when nothing was ever
/// set: the densest scene content a normal negative holds, relative
/// to its base.
pub const DEFAULT_WHITE: f32 = 2.0;

/// The auto black point's percentile of density over the frame:
/// the 0.1th percentile.
pub const AUTO_BLACK_PERCENTILE: f32 = 0.001;

/// The auto white point's percentile of density over the frame:
/// the 99.9th percentile.
pub const AUTO_WHITE_PERCENTILE: f32 = 0.999;

/// The density histogram's low end, for the auto points: a density
/// relative to the base cannot go below `-DENSITY_CEILING`.
const HISTOGRAM_LOW: f32 = -DENSITY_CEILING;

/// The density histogram's high end, for the auto points.
const HISTOGRAM_HIGH: f32 = DENSITY_CEILING;

/// The density histogram's bin width: 0.01 of density, 800 bins
/// over the range.
const HISTOGRAM_STEP: f32 = 0.01;

/// The density histogram's bin count.
const HISTOGRAM_BINS: usize = 800;

/// What kind of film the frame is: what the conversion does with
/// the base and the black and white points. The edit crate holds
/// the same names; this one is the core's own, since
/// `greycard-core` must never depend on the edit schema.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilmType {
    /// C-41 or ECN-2: an orange mask, removed by the base
    /// subtraction, and per-channel black and white points.
    ColorNegative,
    /// A mono negative: no orange mask, and the three channels
    /// share one black and one white point, and one base, so the
    /// output is neutral.
    BlackWhiteNegative,
    /// A positive, E-6: the op is a no-op, and the engine does not
    /// add the stage at all.
    Slide,
}

/// The Negative stage's options, resolved from the edit before the
/// stage runs. No file reads, no random numbers, no time inside the
/// op: the same image and options give the same output, bit for bit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NegativeOptions {
    /// What kind of film the frame is.
    pub film_type: FilmType,
    /// The film base, in linear working space, per channel: the
    /// sampled base, or the fallback the edit resolves when none
    /// was sampled.
    pub base: [f32; 3],
    /// The conversion exposure, in stops.
    pub exposure: f32,
    /// Filtration, in stops per channel.
    pub balance: [f32; 3],
    /// The black point, in density, per channel: the thinnest scene
    /// content. Used only when [`Self::auto_black_white`] is off.
    pub black: [f32; 3],
    /// The white point, in density, per channel: the densest scene
    /// content. Used only when [`Self::auto_black_white`] is off.
    pub white: [f32; 3],
    /// Whether the black and white points are measured from the
    /// frame's histogram rather than the stored values above.
    pub auto_black_white: bool,
    /// The roll's black point, in density, per channel, where a roll
    /// measurement laid one here: the auto points when
    /// [`Self::auto_black_white`] is on and this and
    /// [`Self::roll_white`] are both set, instead of measuring the
    /// frame's own histogram. The per-frame auto is what a frame
    /// converts at otherwise.
    pub roll_black: Option<[f32; 3]>,
    /// The roll's white point, in density, per channel: beside
    /// [`Self::roll_black`].
    pub roll_white: Option<[f32; 3]>,
    /// Whether the three channels share one black and one white
    /// point, taken as the median of the three.
    pub black_white_linked: bool,
    /// The stock curve, resolved from the stock the edit names, or
    /// None for the neutral conversion. Applied after the mapping,
    /// in positive linear space, per channel; it does not change
    /// the base, the black and white points, or the exposure. A
    /// black and white conversion runs with the curve's channel
    /// mean, so no stock curve can put a color cast on a mono
    /// picture (see [`resolve`]).
    pub stock_curve: Option<StockCurve>,
}

impl Default for NegativeOptions {
    fn default() -> Self {
        Self {
            film_type: FilmType::ColorNegative,
            base: [1.0; 3],
            exposure: 0.0,
            balance: [0.0; 3],
            black: [DEFAULT_BLACK; 3],
            white: [DEFAULT_WHITE; 3],
            auto_black_white: false,
            roll_black: None,
            roll_white: None,
            black_white_linked: true,
            stock_curve: None,
        }
    }
}

/// What a conversion did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NegativeStats {
    /// The base used, working-space RGB.
    pub base: [f32; 3],
    /// The black point used, in density, per channel.
    pub black: [f32; 3],
    /// The white point used, in density, per channel.
    pub white: [f32; 3],
    /// Whether the black and white points were the auto ones.
    pub auto: bool,
    /// Pixels with any channel at or below the pedestal floor: too
    /// dense for the scan to read.
    pub clipped: usize,
    /// Channel samples at or below the pedestal floor.
    pub floor_channels: usize,
}

/// The density of `transmittance` relative to `base`, in stops of
/// density: `0` at the base, positive for denser film. A channel
/// brighter than the base reads negative, which is correct.
fn relative_density(transmittance: f32, base: f32) -> f32 {
    -transmittance.max(FLOOR).log10() + base.max(FLOOR).log10()
}

/// The median of three values: the shared point when the channels
/// are linked, or for black and white film. Values that are not
/// finite are not points, and are left out before the sort, as the
/// trimmed median already does: the median of the finite
/// survivors, the mean of the two middles for an even survivor
/// count. None finite falls back to `default`, so a NaN point from
/// a hand-edited or corrupt sidecar never flows through resolve
/// into a NaN pixel.
fn median3(v: [f32; 3], default: f32) -> f32 {
    let mut finite: Vec<f32> = v.iter().copied().filter(|x| x.is_finite()).collect();
    if finite.is_empty() {
        return default;
    }
    finite.sort_by(|a, b| a.total_cmp(b));
    let mid = finite.len() / 2;
    if finite.len() % 2 == 1 {
        finite[mid]
    } else {
        (finite[mid - 1] + finite[mid]) / 2.0
    }
}

/// The frame's auto black and white points, per channel: the
/// 0.1th and 99.9th percentiles of density relative to `base`,
/// over the frame. Measured by a histogram, not by sorting the
/// frame: one pass and three small histograms, so the cost does
/// not grow with the frame beyond the pass itself. The working
/// picture as it stands is the cropped frame, so the film border
/// is excluded when a crop is set. There is deliberately no
/// bright-pixel exclusion here: one was tried (a channel brighter
/// than the base by more than 0.1 of density was not counted, to
/// keep the light panel and sprocket holes out of the black
/// point), and it was reverted. It assumes the base is within 0.1
/// of the true clear film, and a sampled base can be further off
/// than that: on the Portra test frame a sampled base put the
/// clear film at about -0.2 of density, the exclusion dropped it,
/// the black point landed on scene content instead, and the
/// conversion came out with a red cast of B-R -60 where the
/// unlinked points without it read -3. And on the same frame with
/// the fallback base it changed nothing at the dark end. So the
/// 0.1th percentile stands as the black point, with its known
/// fragility: bright contamination at about the 0.1 percent level
/// moves it, and the answer for a strip scan is the roll
/// measurement's trimmed median across frames, or a crop to the
/// frame. An empty picture takes the defaults.
pub fn auto_points(image: &WorkingImage, base: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let n = image.width * image.height;
    if n == 0 {
        return ([DEFAULT_BLACK; 3], [DEFAULT_WHITE; 3]);
    }
    let mut histogram = [[0u32; HISTOGRAM_BINS]; 3];
    for px in image.pixels() {
        for c in 0..3 {
            let d = relative_density(px[c], base[c]);
            let bin = ((d - HISTOGRAM_LOW) / HISTOGRAM_STEP) as usize;
            histogram[c][bin.min(HISTOGRAM_BINS - 1)] += 1;
        }
    }
    let at = |channel: usize, percentile: f32| -> f32 {
        let want = (percentile * n as f32).ceil().max(1.0) as u32;
        let mut seen = 0u32;
        for (bin, count) in histogram[channel].iter().enumerate() {
            seen += count;
            if seen >= want {
                return HISTOGRAM_LOW + (bin as f32 + 0.5) * HISTOGRAM_STEP;
            }
        }
        HISTOGRAM_HIGH
    };
    let black = [0, 1, 2].map(|c| at(c, AUTO_BLACK_PERCENTILE));
    let white = [0, 1, 2].map(|c| at(c, AUTO_WHITE_PERCENTILE));
    (black, white)
}

/// The auto color balance for a frame: the per-channel filtration,
/// in stops, that brings the frame's midtones to neutral, from the
/// frame's own histogram. The median density relative to `base`,
/// per channel, is the frame's midtone in density space; the balance
/// is the distance from each channel's median to the mean of the
/// three, in stops, so adding it puts all three medians on the same
/// density. It is a button the user presses, never an automatic
/// step: nothing about a negative is decided on import, per Open
/// Negative Initiative's rule, and this is the Phase 3 auto, not
/// the Phase 1 manual balance. It is distinct from the manual
/// balance in one more way: it is measured, not set, and pressing
/// it again measures again from the frame as it stands, not from
/// the balance already laid, so it does not drift.
///
/// The medians are measured on the un-balanced densities, the same
/// densities [`auto_points`] measures: the auto black and white
/// points are measured on them too, so the balance shifts the
/// picture against fixed points, and a balance that equalizes the
/// medians moves the midtones toward neutral instead of cancelling
/// itself out. The balance is clamped to the sliders' range, -2 to
/// +2 stops: a frame further out than that is a frame to balance by
/// hand, not one to force.
///
/// A strip scan biases the medians toward the clear film, which
/// reads as density 0 in every channel after the base subtraction:
/// the border dilutes the cast estimate toward zero, it does not
/// invent one. On a cropped frame the medians are the scene's. An
/// empty picture balances nothing.
pub fn auto_color_balance(image: &WorkingImage, base: [f32; 3]) -> [f32; 3] {
    let n = image.width * image.height;
    if n == 0 {
        return [0.0; 3];
    }
    let mut histogram = [[0u32; HISTOGRAM_BINS]; 3];
    for px in image.pixels() {
        for c in 0..3 {
            let d = relative_density(px[c], base[c]);
            let bin = ((d - HISTOGRAM_LOW) / HISTOGRAM_STEP) as usize;
            histogram[c][bin.min(HISTOGRAM_BINS - 1)] += 1;
        }
    }
    let median = |channel: usize| -> f32 {
        let want = (0.5 * n as f32).ceil().max(1.0) as u32;
        let mut seen = 0u32;
        for (bin, count) in histogram[channel].iter().enumerate() {
            seen += count;
            if seen >= want {
                return HISTOGRAM_LOW + (bin as f32 + 0.5) * HISTOGRAM_STEP;
            }
        }
        HISTOGRAM_HIGH
    };
    let medians = [0, 1, 2].map(median);
    let mean = (medians[0] + medians[1] + medians[2]) / 3.0;
    medians.map(|m| ((mean - m) / DENSITY_PER_STOP).clamp(-2.0, 2.0))
}

/// The roll's auto color: the per-channel median of the frames'
/// balances, so one frame's balance does not set the roll. The
/// median of an even count is the mean of the two middles; an
/// empty roll balances nothing. Non-finite balances are not
/// measurements and are left out before the sort.
pub fn median_balance(balances: &[[f32; 3]]) -> [f32; 3] {
    [0, 1, 2].map(|c| {
        let mut values: Vec<f32> = balances
            .iter()
            .map(|b| b[c])
            .filter(|v| v.is_finite())
            .collect();
        if values.is_empty() {
            return 0.0;
        }
        values.sort_by(|a, b| a.total_cmp(b));
        let mid = values.len() / 2;
        if values.len() % 2 == 1 {
            values[mid]
        } else {
            (values[mid - 1] + values[mid]) / 2.0
        }
    })
}
/// CPU reference run the same numbers: a black and white negative's
/// base and balance shared as their means, and the points measured
/// from the frame, or taken from the roll where the auto toggle is
/// on and the roll laid points here, or the stored ones. Measured
/// points stay per-channel: the spec's mapping (§5.3 step 6, §6.3)
/// is per-channel, and the measurement is per-channel. The link
/// switch governs only the stored manual points. Black and white
/// film keeps the shared points, as the spec asks: its channels are
/// one silver, and the shared points are what keep it neutral. The
/// auto toggle is left as it was: the points in the result are the
/// points in effect, and the caller reads whether they are auto
/// from the toggle. A Slide resolves only its base and balance; its
/// points are never measured, since the op is a no-op for it.
pub fn resolve(image: &WorkingImage, options: &NegativeOptions) -> NegativeOptions {
    let mut resolved = *options;
    if options.film_type == FilmType::BlackWhiteNegative {
        let mean = (options.base[0] + options.base[1] + options.base[2]) / 3.0;
        resolved.base = [mean; 3];
        let mean = (options.balance[0] + options.balance[1] + options.balance[2]) / 3.0;
        resolved.balance = [mean; 3];
        // A stock curve on a mono conversion is its channel mean:
        // the three channels are one silver after the averaging
        // below, so a per-channel curve would tint the picture.
        // A mono stock's file already carries the same points on
        // all three channels, so the mean is its own curve.
        resolved.stock_curve = resolved.stock_curve.map(|curve| curve.mono());
    }
    if options.film_type == FilmType::Slide {
        return resolved;
    }
    if options.auto_black_white {
        let (black, white) = match (options.roll_black, options.roll_white) {
            (Some(black), Some(white)) => (black, white),
            _ => auto_points(image, resolved.base),
        };
        resolved.black = black;
        resolved.white = white;
    }
    // Sharing measured points through the median turns any
    // per-channel difference into a cast: the shared black point
    // cannot absorb a per-channel offset, so a base sampled a
    // little off in one channel, or a white-balance gain, comes out
    // as (error_c - median error) / range on the whole frame. The
    // link is a manual-points convenience, so it applies only to
    // the stored points; black and white film keeps the shared
    // points either way, as the spec asks.
    if options.film_type == FilmType::BlackWhiteNegative
        || (!options.auto_black_white && options.black_white_linked)
    {
        resolved.black = [median3(resolved.black, DEFAULT_BLACK); 3];
        resolved.white = [median3(resolved.white, DEFAULT_WHITE); 3];
    }
    resolved
}

/// Convert `image` in place, from a negative to a positive, and
/// say what was used and what was clipped. Pure and deterministic:
/// the same image and options give the same output, bit for bit.
/// A Slide is a no-op, and the image is left untouched.
///
/// A black and white negative is neutral by construction: its three
/// channels are averaged in transmittance before the density math,
/// so the output is one density per pixel, not three. The shared
/// base, balance, and points alone did not do that: a scan's own
/// channel imbalance survives them, since each channel still maps
/// its own transmittance, and inversion flips the imbalance into a
/// cool tint in the midtones. Averaging first is the fix: the three
/// channels are three readings of the same silver, and their mean
/// is the reading. Color film keeps its channels apart: its
/// imbalance is color information, not a cast to remove.
pub fn negative(image: &mut WorkingImage, options: &NegativeOptions) -> NegativeStats {
    let resolved = resolve(image, options);
    let stats =
        |black: [f32; 3], white: [f32; 3], clipped: usize, floor_channels: usize| NegativeStats {
            base: resolved.base,
            black,
            white,
            auto: options.auto_black_white,
            clipped,
            floor_channels,
        };
    if resolved.film_type == FilmType::Slide {
        return stats(options.black, options.white, 0, 0);
    }
    let base_density = resolved.base.map(|b| -b.max(FLOOR).log10());
    let exposure = resolved.exposure * DENSITY_PER_STOP;
    let black = resolved.black;
    let white = resolved.white;
    let balance = resolved.balance;
    let stock_curve = resolved.stock_curve;
    let black_white = resolved.film_type == FilmType::BlackWhiteNegative;
    let clipped = AtomicUsize::new(0);
    let floor_channels = AtomicUsize::new(0);
    image.data.par_chunks_mut(3).for_each(|px| {
        // A mono pixel's transmittance is its channels' mean: see
        // the doc comment above.
        let t = if black_white {
            [(px[0] + px[1] + px[2]) / 3.0; 3]
        } else {
            [px[0], px[1], px[2]]
        };
        let mut floor_here = 0;
        for c in 0..3 {
            if t[c] <= FLOOR {
                floor_here += 1;
            }
            let mut d = -t[c].max(FLOOR).log10() - base_density[c];
            d += balance[c] * DENSITY_PER_STOP;
            d += exposure;
            let range = (white[c] - black[c]).max(0.001);
            let mut p = ((d - black[c]) / range).clamp(0.0, 1.0);
            // The stock curve, after the mapping: a gentle
            // per-channel adjustment in positive linear space. It
            // does not move the base, the points, or the exposure,
            // and it never re-opens a clamped value: the mapping
            // already put the pixel in 0 to 1.
            if let Some(curve) = &stock_curve {
                p = curve.sample(c, p);
            }
            px[c] = p;
        }
        if floor_here > 0 {
            clipped.fetch_add(1, Ordering::Relaxed);
            floor_channels.fetch_add(floor_here, Ordering::Relaxed);
        }
    });
    stats(
        black,
        white,
        clipped.load(Ordering::Relaxed),
        floor_channels.load(Ordering::Relaxed),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-row image of the pixels given.
    fn image_of(pixels: &[[f32; 3]]) -> WorkingImage {
        let data: Vec<f32> = pixels.iter().flatten().copied().collect();
        WorkingImage::from_data(pixels.len(), 1, data).expect("a row of pixels")
    }

    /// Options at a base, with manual black and white points, the
    /// channels unlinked so each channel's own points are read.
    fn manual(base: [f32; 3], black: [f32; 3], white: [f32; 3]) -> NegativeOptions {
        NegativeOptions {
            base,
            black,
            white,
            black_white_linked: false,
            ..NegativeOptions::default()
        }
    }

    /// The transmittance of a density `d` above `base`: what a patch
    /// of that density scans as, computed here, not by the op.
    fn transmittance(base: f32, d: f32) -> f32 {
        base * 10f32.powf(-d)
    }

    /// Two pixels the same within f32 rounding in a log: a density
    /// through `log10` and back rarely lands on 1.0 exactly.
    fn assert_close(got: [f32; 3], want: [f32; 3]) {
        for c in 0..3 {
            assert!(
                (got[c] - want[c]).abs() < 1e-5,
                "channel {c}: {got:?} is not {want:?}"
            );
        }
    }

    #[test]
    fn the_floor_is_the_density_ceiling() {
        assert!((FLOOR.log10() + DENSITY_CEILING).abs() < 1e-6);
        assert_eq!(FLOOR, 0.0001);
        assert!((DENSITY_PER_STOP - 0.3).abs() < 1e-6);
    }

    #[test]
    fn clear_film_maps_to_black_not_white() {
        // The spec's section 8.1 item 2 says clear film maps to
        // white; it cannot hold with the pseudocode in section 5.3,
        // with section 6.3, or with the sky brighter than the ground.
        // Clear film is unexposed film, the darkest scene there is,
        // so it maps to black. The design note says why.
        let base = [0.8, 0.5, 0.3];
        let mut image = image_of(&[base]);
        let stats = negative(&mut image, &manual(base, [0.0; 3], [2.0; 3]));
        assert_eq!(image.pixel(0, 0), [0.0; 3]);
        assert_eq!(stats.clipped, 0);
        assert_eq!(stats.floor_channels, 0);
        // And a dense negative maps to white.
        let mut dense = image_of(&[[0.008, 0.005, 0.003]]);
        negative(&mut dense, &manual(base, [0.0; 3], [2.0; 3]));
        assert_close(dense.pixel(0, 0), [1.0; 3]);
    }

    #[test]
    fn a_density_0_3_above_base_maps_to_a_known_positive() {
        let base = [0.8, 0.5, 0.3];
        let pixel = [
            transmittance(base[0], 0.3),
            transmittance(base[1], 0.3),
            transmittance(base[2], 0.3),
        ];
        let mut image = image_of(&[pixel]);
        negative(&mut image, &manual(base, [0.0; 3], [2.0; 3]));
        // d is 0.3 in every channel, over a range of 2.0.
        assert!((image.pixel(0, 0)[0] - 0.15).abs() < 1e-5);
        assert!((image.pixel(0, 0)[1] - 0.15).abs() < 1e-5);
        assert!((image.pixel(0, 0)[2] - 0.15).abs() < 1e-5);
    }

    #[test]
    fn a_density_below_base_is_not_clamped_before_the_mapping() {
        // A channel brighter than the base is a negative density,
        // and it must reach the mapping: clamping it to zero first
        // would crush the brightest highlights.
        let base = [0.8, 0.5, 0.3];
        let pixel = [
            transmittance(base[0], -0.3),
            transmittance(base[1], -0.3),
            transmittance(base[2], -0.3),
        ];
        let mut image = image_of(&[pixel]);
        negative(&mut image, &manual(base, [-0.5; 3], [1.5; 3]));
        // d is -0.3, over a range of 2.0 from -0.5: 0.1.
        for c in 0..3 {
            assert!((image.pixel(0, 0)[c] - 0.1).abs() < 1e-5, "{c}");
        }
    }

    #[test]
    fn the_black_and_white_points_map_0_half_and_1() {
        let base = [0.5; 3];
        let black = [0.2; 3];
        let white = [1.8; 3];
        let pixels = [
            [transmittance(0.5, 0.2); 3],
            [transmittance(0.5, 1.0); 3],
            [transmittance(0.5, 1.8); 3],
        ];
        let mut image = image_of(&pixels);
        negative(&mut image, &manual(base, black, white));
        assert_eq!(image.pixel(0, 0), [0.0; 3]);
        assert!((image.pixel(1, 0)[0] - 0.5).abs() < 1e-5);
        assert_close(image.pixel(2, 0), [1.0; 3]);
    }

    #[test]
    fn balance_plus_one_stop_brightens_that_channel_only() {
        let base = [0.5; 3];
        let mut image = image_of(&[[0.5; 3]]);
        let mut options = manual(base, [0.0; 3], [2.0; 3]);
        options.balance = [1.0, 0.0, 0.0];
        negative(&mut image, &options);
        // Red gains 0.3 of density over a range of 2.0: 0.15.
        assert!((image.pixel(0, 0)[0] - 0.15).abs() < 1e-5);
        assert_eq!(image.pixel(0, 0)[1], 0.0);
        assert_eq!(image.pixel(0, 0)[2], 0.0);
    }

    #[test]
    fn exposure_plus_one_stop_brightens_every_channel() {
        let base = [0.5; 3];
        let mut image = image_of(&[[0.5; 3]]);
        let mut options = manual(base, [0.0; 3], [2.0; 3]);
        options.exposure = 1.0;
        negative(&mut image, &options);
        assert!((image.pixel(0, 0)[0] - 0.15).abs() < 1e-5);
        assert!((image.pixel(0, 0)[1] - 0.15).abs() < 1e-5);
        assert!((image.pixel(0, 0)[2] - 0.15).abs() < 1e-5);
        // And the color default, +1.50, brightens by 0.45 of density.
        options.exposure = 1.5;
        let mut again = image_of(&[[0.5; 3]]);
        negative(&mut again, &options);
        assert!((again.pixel(0, 0)[0] - 0.225).abs() < 1e-5);
    }

    #[test]
    fn a_pixel_at_zero_is_the_ceiling_not_nan_and_is_counted() {
        let mut image = image_of(&[[0.0, 0.0, 0.0], [2.0, 0.5, 0.25]]);
        let stats = negative(&mut image, &manual([1.0; 3], [0.0; 3], [2.0; 3]));
        // The zero pixel is density 4.0 over a range of 2.0, clamped
        // to 1, and finite.
        assert_eq!(image.pixel(0, 0), [1.0; 3]);
        assert!(image.pixel(0, 0).iter().all(|v| v.is_finite()));
        // The bright pixel: densities -0.301, 0.301, 0.602, mapped
        // over 0 to 2, the first clamped at 0.
        assert!((image.pixel(1, 0)[0] - 0.0).abs() < 1e-5);
        assert!((image.pixel(1, 0)[1] - 0.1505).abs() < 1e-4);
        assert!((image.pixel(1, 0)[2] - std::f32::consts::LOG10_2).abs() < 1e-4);
        assert_eq!(stats.clipped, 1, "one pixel at the floor");
        assert_eq!(stats.floor_channels, 3, "its three channels");
    }

    #[test]
    fn the_mapping_is_monotone_in_density() {
        let base = [0.5; 3];
        let pixels: Vec<[f32; 3]> = (0..=30)
            .map(|i| [transmittance(0.5, i as f32 * 0.1); 3])
            .collect();
        let mut image = image_of(&pixels);
        negative(&mut image, &manual(base, [0.0; 3], [2.0; 3]));
        let mut last = -1.0f32;
        for x in 0..pixels.len() {
            let v = image.pixel(x, 0)[0];
            assert!(v >= last, "density step {x}: {v} after {last}");
            last = v;
        }
        assert_eq!(image.pixel(0, 0)[0], 0.0);
        assert!(
            (image.pixel(20, 0)[0] - 1.0).abs() < 1e-5,
            "density 2.0 is white"
        );
        assert_eq!(image.pixel(30, 0)[0], 1.0, "past white stays white");
    }

    #[test]
    fn density_inversion_keeps_the_highlights_room_a_plain_flip_does_not() {
        // Two dense patches, 0.3 of density apart, both bright scene.
        // The spec's section 8.3 item 4 says the sky is darker than
        // the ground after a plain invert; on linear transmittance
        // that cannot hold, since 1 - x is monotone too. What is
        // true, and what this test holds, is the section 6.1 claim:
        // density inversion spreads each stop the same distance
        // apart, so the highlights keep their room, while a plain
        // flip crowds them. The design note says so.
        let base = [0.5; 3];
        let sky = [transmittance(0.5, 1.0), transmittance(0.5, 1.3)];
        let mut image = image_of(&[[sky[0]; 3], [sky[1]; 3]]);
        negative(&mut image, &manual(base, [0.0; 3], [2.0; 3]));
        let density_gap = (image.pixel(1, 0)[0] - image.pixel(0, 0)[0]).abs();
        assert!((density_gap - 0.15).abs() < 1e-5, "{density_gap}");
        // The plain flip of the same two scan values.
        let plain_gap = ((1.0 - sky[1]) - (1.0 - sky[0])).abs();
        assert!(
            density_gap > plain_gap * 2.0,
            "{density_gap} vs {plain_gap}"
        );
    }

    #[test]
    fn black_and_white_is_neutral_even_off_a_tinted_base() {
        // A neutral grey through a tinted base: the shared base and
        // the shared points leave no channel standing apart.
        let base = [0.9, 0.7, 0.5];
        let mut image = image_of(&[[0.4, 0.4, 0.4]]);
        let options = NegativeOptions {
            film_type: FilmType::BlackWhiteNegative,
            base,
            black: [0.1, 0.2, 0.3],
            white: [1.7, 1.8, 1.9],
            ..NegativeOptions::default()
        };
        let stats = negative(&mut image, &options);
        let px = image.pixel(0, 0);
        assert_eq!(px[0], px[1]);
        assert_eq!(px[1], px[2]);
        assert_eq!(stats.black, [0.2; 3], "the median of the three");
        assert_eq!(stats.white, [1.8; 3]);
        assert_eq!(stats.base, [0.7; 3], "the mean of the base");
    }

    #[test]
    fn black_and_white_shares_the_balance_too() {
        // A per-channel balance must not tint a mono conversion:
        // [1, -1, 0] shares to a mean of zero, so the pixel lands
        // where an unfiltered one does, and [1, 1, 1] shares to
        // one stop, a uniform brightening. By hand, base mean 0.7,
        // density of 0.4 is 0.39794, base density 0.15490, so d is
        // 0.24304; over black 0.2 and white 1.8 that is 0.02690,
        // and one stop more is 0.54304 over the same range, 0.21440.
        let base = [0.9, 0.7, 0.5];
        let mut image = image_of(&[[0.4, 0.4, 0.4]]);
        let options = NegativeOptions {
            film_type: FilmType::BlackWhiteNegative,
            base,
            balance: [1.0, -1.0, 0.0],
            black: [0.1, 0.2, 0.3],
            white: [1.7, 1.8, 1.9],
            ..NegativeOptions::default()
        };
        negative(&mut image, &options);
        let px = image.pixel(0, 0);
        assert_eq!(px[0], px[1]);
        assert_eq!(px[1], px[2]);
        assert_close(px, [0.0269; 3]);
        let mut image = image_of(&[[0.4, 0.4, 0.4]]);
        let options = NegativeOptions {
            balance: [1.0; 3],
            ..options
        };
        negative(&mut image, &options);
        let px = image.pixel(0, 0);
        assert_eq!(px[0], px[1]);
        assert_eq!(px[1], px[2]);
        assert_close(px, [0.2144; 3]);
    }

    #[test]
    fn linked_channels_share_the_median_and_unlinked_keep_theirs() {
        let base = [0.5; 3];
        let linked = NegativeOptions {
            black_white_linked: true,
            ..manual(base, [0.1, 0.2, 0.3], [1.7, 1.8, 1.9])
        };
        let mut image = image_of(&[[0.5; 3]]);
        let stats = negative(&mut image, &linked);
        assert_eq!(stats.black, [0.2; 3]);
        assert_eq!(stats.white, [1.8; 3]);
        let unlinked = NegativeOptions {
            black_white_linked: false,
            ..linked
        };
        let mut image = image_of(&[[0.5; 3]]);
        let stats = negative(&mut image, &unlinked);
        assert_eq!(stats.black, [0.1, 0.2, 0.3]);
        assert_eq!(stats.white, [1.7, 1.8, 1.9]);
    }

    #[test]
    fn the_auto_points_measure_the_frames_histogram() {
        // A thousand pixels, densities spread evenly from 0 to 2
        // relative to the base: the 0.1th percentile is near 0.002
        // and the 99.9th near 1.998.
        let base = [0.5; 3];
        let pixels: Vec<[f32; 3]> = (0..1000)
            .map(|i| [transmittance(0.5, 2.0 * i as f32 / 999.0); 3])
            .collect();
        let image = image_of(&pixels);
        let (black, white) = auto_points(&image, base);
        assert!((black[0] - 0.002).abs() < 0.02, "{black:?}");
        assert!((white[0] - 1.998).abs() < 0.02, "{white:?}");
        // And the op with auto on maps the frame's ends to 0 and 1.
        let mut image = image_of(&pixels);
        let options = NegativeOptions {
            base,
            auto_black_white: true,
            ..NegativeOptions::default()
        };
        let stats = negative(&mut image, &options);
        assert!(stats.auto);
        assert_eq!(image.pixel(0, 0)[0], 0.0, "the thinnest pixel");
        assert_eq!(image.pixel(999, 0)[0], 1.0, "the densest pixel");
    }

    #[test]
    fn auto_points_stay_per_channel_so_a_base_error_casts_nothing() {
        // Nick's Portra scan, as the parent calibrated it: the clear
        // film reads about [0.27, 0.11, 0.07] in linear working
        // space, and the sampled base he shot with was [0.18, 0.07,
        // 0.03]. The sample is in the right ballpark, but its error
        // is uneven across the channels, and it is darker than the
        // true base, so the clear film's densities against it are
        // negative, about [-0.18, -0.20, -0.37]. Those densities
        // are counted: the black point lands on the clear film, and
        // each channel's own black point takes its own error. A
        // neutral midtone at density 0.5 above the true base, with
        // the clear film and a dense patch to anchor the auto
        // points, is the frame. Before the fix the shared black
        // point turned the uneven per-channel densities into a cast
        // of about a tenth in linear output. Measured points stay
        // per-channel now, so each channel's own black point takes
        // its own error, and the midtone stays neutral, linked or
        // not: the link governs only the stored manual points.
        let true_base = [0.27, 0.11, 0.07];
        let frame = || {
            let mut pixels = Vec::with_capacity(10_000);
            for _ in 0..8_980 {
                pixels.push([
                    transmittance(true_base[0], 0.5),
                    transmittance(true_base[1], 0.5),
                    transmittance(true_base[2], 0.5),
                ]);
            }
            for _ in 0..1_000 {
                pixels.push(true_base);
            }
            for _ in 0..20 {
                pixels.push([
                    transmittance(true_base[0], 2.0),
                    transmittance(true_base[1], 2.0),
                    transmittance(true_base[2], 2.0),
                ]);
            }
            WorkingImage::from_data(100, 100, pixels.concat()).expect("a frame")
        };
        for linked in [true, false] {
            let options = NegativeOptions {
                base: [0.18, 0.07, 0.03],
                auto_black_white: true,
                exposure: 1.5,
                black_white_linked: linked,
                ..NegativeOptions::default()
            };
            let mut image = frame();
            negative(&mut image, &options);
            let midtone = image.pixel(0, 0);
            assert!(
                (midtone[2] - midtone[0]).abs() < 0.02,
                "linked={linked} midtone {midtone:?} should stay neutral"
            );
        }
    }

    /// The conversion's time on a full 61 MP A7R V frame, CPU: an
    /// ignored timing test, not part of the suite, run as
    /// `cargo test -p greycard-core --lib -- negative_timing
    /// --ignored --nocapture`. The target is under 50 ms for the
    /// stage, excluding demosaic and export. It measures the
    /// resolve (auto points included) and the apply together, on a
    /// flat midtone frame, and prints the median of three runs.
    /// The runs after the first re-convert the converted frame;
    /// the work is the same either way, since the stage's cost does
    /// not depend on the values. Run it in release: debug numbers
    /// are an order of magnitude off and say nothing about the
    /// target.
    #[test]
    #[ignore]
    fn negative_timing_full_frame() {
        use std::time::Instant;
        let (w, h) = (9504, 6336);
        let data = vec![0.35f32; w * h * 3];
        let mut image = WorkingImage::from_data(w, h, data).expect("a 61 MP frame");
        let options = NegativeOptions {
            base: [0.8, 0.5, 0.3],
            auto_black_white: true,
            exposure: 1.5,
            ..NegativeOptions::default()
        };
        let mut times = Vec::with_capacity(3);
        for _ in 0..3 {
            let start = Instant::now();
            negative(&mut image, &options);
            times.push(start.elapsed());
        }
        times.sort();
        println!("negative 9504x6336 CPU: {:?} (median of 3)", times[1]);
    }

    #[test]
    fn slide_leaves_the_picture_alone() {
        let mut image = image_of(&[[0.1, 0.5, 0.9]]);
        let options = NegativeOptions {
            film_type: FilmType::Slide,
            ..NegativeOptions::default()
        };
        let stats = negative(&mut image, &options);
        assert_eq!(image.pixel(0, 0), [0.1, 0.5, 0.9]);
        assert_eq!(stats.clipped, 0);
        assert_eq!(stats.floor_channels, 0);
    }

    #[test]
    fn black_and_white_averages_a_tinted_scan_to_neutral() {
        // The Phase 1 finding: a Tri-X scan is not neutral, its
        // channels read apart (a sky at R=231 G=232 B=234 in the
        // positive, midtones +15 blue), and the shared points alone
        // did not fix it, since each channel still mapped its own
        // transmittance. A tinted scan pixel now converts at its
        // channels' mean: [0.5, 0.4, 0.3] reads as 0.4, and the
        // output is neutral at the mean's value. By hand, base mean
        // 0.7, density of 0.4 is 0.39794, base density 0.15490, so d
        // is 0.24304; over black 0.2 and white 1.8 that is 0.02690.
        let base = [0.9, 0.7, 0.5];
        let mut image = image_of(&[[0.5, 0.4, 0.3]]);
        let options = NegativeOptions {
            film_type: FilmType::BlackWhiteNegative,
            base,
            black: [0.1, 0.2, 0.3],
            white: [1.7, 1.8, 1.9],
            ..NegativeOptions::default()
        };
        let stats = negative(&mut image, &options);
        let px = image.pixel(0, 0);
        assert_eq!(px[0], px[1]);
        assert_eq!(px[1], px[2]);
        assert_close(px, [0.0269; 3]);
        assert_eq!(stats.base, [0.7; 3]);
        // And a color conversion of the same pixel keeps its tint:
        // the averaging is the mono path's only.
        let mut image = image_of(&[[0.5, 0.4, 0.3]]);
        let options = NegativeOptions {
            film_type: FilmType::ColorNegative,
            base,
            black: [0.0; 3],
            white: [2.0; 3],
            black_white_linked: false,
            ..NegativeOptions::default()
        };
        negative(&mut image, &options);
        let px = image.pixel(0, 0);
        assert!(px[0] != px[1] && px[1] != px[2], "{px:?}");
    }

    #[test]
    fn a_single_bright_pixel_moves_the_auto_black_point() {
        // The 0.1th percentile is fragile to bright contamination
        // at the 0.1 percent level, and there is no exclusion to
        // save it: one was tried and reverted (see `auto_points`),
        // because it assumed the base within 0.1 of the true clear
        // film and a sampled base can be further off than that. A
        // thousand pixels, 999 of them scene densities 0 to 2 and
        // one of them panel at 0.45 below the base: the black point
        // is the panel's -0.45, not the scene's thinnest near 0.
        // The answer for a strip scan is the roll measurement's
        // trimmed median across frames, or a crop to the frame.
        let base = [0.5; 3];
        let mut pixels: Vec<[f32; 3]> = (0..999)
            .map(|i| [transmittance(0.5, 2.0 * i as f32 / 998.0); 3])
            .collect();
        pixels.push([transmittance(0.5, -0.45); 3]);
        let image = image_of(&pixels);
        let (black, white) = auto_points(&image, base);
        assert!((black[0] + 0.45).abs() < 0.02, "{black:?}");
        assert!((white[0] - 1.998).abs() < 0.02, "{white:?}");
        // Without the bright pixel the black point is the scene's
        // thinnest, near 0: the single pixel is what moved it.
        let image = image_of(&pixels[..999]);
        let (clean_black, clean_white) = auto_points(&image, base);
        assert!((clean_black[0] - 0.002).abs() < 0.02, "{clean_black:?}");
        assert!((clean_white[0] - 1.998).abs() < 0.02, "{clean_white:?}");
    }

    #[test]
    fn resolve_takes_the_roll_points_when_auto_and_laid() {
        // A frame with roll points laid and auto on converts at the
        // roll's points, not at its own histogram's; the stats say
        // auto, and the resolved options carry the roll's points
        // with the toggle off.
        let base = [0.8, 0.5, 0.3];
        let pixels: Vec<[f32; 3]> = (0..1000)
            .map(|i| [transmittance(0.5, 2.0 * i as f32 / 999.0); 3])
            .collect();
        let mut image = image_of(&pixels);
        let options = NegativeOptions {
            base,
            auto_black_white: true,
            roll_black: Some([0.10; 3]),
            roll_white: Some([1.80; 3]),
            ..NegativeOptions::default()
        };
        let resolved = resolve(&image, &options);
        assert!(
            resolved.auto_black_white,
            "the toggle stays: the points are the auto ones"
        );
        assert_eq!(resolved.black, [0.10; 3]);
        assert_eq!(resolved.white, [1.80; 3]);
        let stats = negative(&mut image, &options);
        assert!(stats.auto);
        assert_eq!(stats.black, [0.10; 3]);
        assert_eq!(stats.white, [1.80; 3]);
        // Without roll points the same frame measures its own.
        // The pixels are the same in every channel, but the base
        // is not, so the densities differ per channel by
        // log10(base_c): black [0.205, 0.005, -0.225], white
        // [2.205, 1.995, 1.775]. The points stay per-channel; the
        // old test read the shared median here and asserted only
        // the middle channel.
        let options = NegativeOptions {
            base,
            auto_black_white: true,
            ..NegativeOptions::default()
        };
        let mut image = image_of(&pixels);
        let stats = negative(&mut image, &options);
        assert!(stats.auto);
        assert!((stats.black[0] - 0.205).abs() < 0.02, "{:?}", stats.black);
        assert!((stats.black[1] - 0.005).abs() < 0.02, "{:?}", stats.black);
        assert!((stats.black[2] + 0.225).abs() < 0.02, "{:?}", stats.black);
        assert!((stats.white[0] - 2.205).abs() < 0.02, "{:?}", stats.white);
        assert!((stats.white[1] - 1.995).abs() < 0.02, "{:?}", stats.white);
        assert!((stats.white[2] - 1.775).abs() < 0.02, "{:?}", stats.white);
    }

    #[test]
    fn resolve_keeps_the_roll_points_per_channel() {
        // Roll points with a spread stay per-channel, linked or
        // not: they are measured, and sharing them through the
        // median would turn their per-channel spread into a cast,
        // as the per-frame auto's would. The link governs only the
        // stored manual points.
        let image = image_of(&[[0.5; 3]]);
        let options = NegativeOptions {
            auto_black_white: true,
            black_white_linked: true,
            roll_black: Some([0.05, 0.10, 0.15]),
            roll_white: Some([1.70, 1.80, 1.90]),
            ..NegativeOptions::default()
        };
        let resolved = resolve(&image, &options);
        assert_eq!(resolved.black, [0.05, 0.10, 0.15]);
        assert_eq!(resolved.white, [1.70, 1.80, 1.90]);
        // Unlinked keeps the spread too.
        let options = NegativeOptions {
            black_white_linked: false,
            ..options
        };
        let resolved = resolve(&image, &options);
        assert_eq!(resolved.black, [0.05, 0.10, 0.15]);
        assert_eq!(resolved.white, [1.70, 1.80, 1.90]);
    }

    #[test]
    fn resolve_does_not_panic_on_a_nan_manual_point() {
        // A NaN manual point from a hand-edited or corrupt sidecar
        // reaches resolve with the link on, which takes the median:
        // the median filters to the finite values first, so one
        // NaN leaves the mean of the two finite survivors as the
        // shared point, instead of the sort panicking the worker
        // or the render path.
        let image = image_of(&[[0.5; 3]]);
        let options = NegativeOptions {
            black: [0.1, f32::NAN, 0.3],
            white: [1.7, 1.8, f32::NAN],
            auto_black_white: false,
            black_white_linked: true,
            ..NegativeOptions::default()
        };
        let resolved = resolve(&image, &options);
        assert_eq!(resolved.black, [0.2; 3]);
        assert_eq!(resolved.white, [1.75; 3]);
        // And the conversion itself runs on those points.
        let mut image = image_of(&[[0.5; 3]]);
        let stats = negative(&mut image, &options);
        assert_eq!(stats.black, [0.2; 3]);
        assert_eq!(stats.white, [1.75; 3]);
    }

    #[test]
    fn resolve_takes_the_single_finite_point_with_two_nans() {
        // Two NaNs leave one finite survivor, and that survivor
        // is the shared point: sorting NaN to the end would have
        // read NaN as the median instead.
        let image = image_of(&[[0.5; 3]]);
        let options = NegativeOptions {
            black: [f32::NAN, f32::NAN, 0.3],
            white: [1.7, f32::NAN, f32::NAN],
            auto_black_white: false,
            black_white_linked: true,
            ..NegativeOptions::default()
        };
        let resolved = resolve(&image, &options);
        assert_eq!(resolved.black, [0.3; 3]);
        assert_eq!(resolved.white, [1.7; 3]);
    }

    #[test]
    fn a_stock_curve_adjusts_the_positive_after_the_mapping() {
        // A curve that lifts the quarter: at input 0.25 it reads
        // 0.35. A pixel mapping to 0.25 without a curve maps to
        // 0.35 with it, and the endpoints stay put: 0 stays 0 and
        // 1 stays 1, so the curve does not move the black or the
        // white point, only the tones between them. By hand, base
        // 0.5, density 0.5 above base over black 0 and white 2 is
        // 0.25.
        let mut points = [Vec::new(), Vec::new(), Vec::new()];
        for channel in points.iter_mut() {
            *channel = vec![
                [0.0, 0.0],
                [0.25, 0.35],
                [0.5, 0.5],
                [0.75, 0.75],
                [1.0, 1.0],
            ];
        }
        let curve = StockCurve::from_points(&points).expect("a curve");
        let options = NegativeOptions {
            stock_curve: Some(curve),
            ..manual([0.5; 3], [0.0; 3], [2.0; 3])
        };
        let mut image = image_of(&[
            [transmittance(0.5, 0.5); 3],
            [0.5; 3],
            [transmittance(0.5, 2.0); 3],
        ]);
        negative(&mut image, &options);
        assert!(
            (image.pixel(0, 0)[0] - 0.35).abs() < 1e-5,
            "{:?}",
            image.pixel(0, 0)
        );
        assert_eq!(image.pixel(1, 0), [0.0; 3], "clear film stays black");
        // The densest pixel maps to 1 through f32 log10 rounding,
        // so it reads 1 within rounding, not exactly 1.
        assert_close(image.pixel(2, 0), [1.0; 3]);
        // And without the curve the same pixel reads 0.25.
        let mut image = image_of(&[[transmittance(0.5, 0.5); 3]]);
        negative(&mut image, &manual([0.5; 3], [0.0; 3], [2.0; 3]));
        assert!((image.pixel(0, 0)[0] - 0.25).abs() < 1e-5);
    }

    #[test]
    fn a_stock_curve_does_not_change_the_base_or_the_points() {
        // The same curve, two bases: the stats carry the base and
        // the points the conversion ran with, and the curve is not
        // in them. The curve's lift is visible in the pixels, and
        // the base and points are the options' own.
        let mut points = [Vec::new(), Vec::new(), Vec::new()];
        for channel in points.iter_mut() {
            *channel = vec![
                [0.0, 0.0],
                [0.25, 0.35],
                [0.5, 0.5],
                [0.75, 0.75],
                [1.0, 1.0],
            ];
        }
        let curve = StockCurve::from_points(&points).expect("a curve");
        let options = NegativeOptions {
            stock_curve: Some(curve),
            ..manual([0.5; 3], [0.0; 3], [2.0; 3])
        };
        let mut image = image_of(&[[0.5; 3]]);
        let stats = negative(&mut image, &options);
        assert_eq!(stats.base, [0.5; 3]);
        assert_eq!(stats.black, [0.0; 3]);
        assert_eq!(stats.white, [2.0; 3]);
        assert_eq!(image.pixel(0, 0), [0.0; 3], "the curve reads 0 at 0");
    }

    #[test]
    fn a_color_curve_on_a_mono_frame_is_its_mean_not_a_cast() {
        // A color curve laid on a black and white frame: resolve
        // takes the channels' mean, so the mono output stays
        // neutral, at the mean curve's value. The mean of the
        // three lifts at the quarter (0.35, 0.25, 0.25) is
        // 0.28333, and the pixel maps to 0.25 without a curve.
        let points: [Vec<[f32; 2]>; 3] = [
            vec![
                [0.0, 0.0],
                [0.25, 0.35],
                [0.5, 0.5],
                [0.75, 0.75],
                [1.0, 1.0],
            ],
            vec![
                [0.0, 0.0],
                [0.25, 0.25],
                [0.5, 0.5],
                [0.75, 0.75],
                [1.0, 1.0],
            ],
            vec![
                [0.0, 0.0],
                [0.25, 0.25],
                [0.5, 0.5],
                [0.75, 0.75],
                [1.0, 1.0],
            ],
        ];
        let curve = StockCurve::from_points(&points).expect("a curve");
        let options = NegativeOptions {
            film_type: FilmType::BlackWhiteNegative,
            stock_curve: Some(curve),
            base: [0.5; 3],
            black: [0.0; 3],
            white: [2.0; 3],
            ..NegativeOptions::default()
        };
        let resolved = resolve(&image_of(&[[0.5; 3]]), &options);
        let mean = resolved.stock_curve.expect("a curve");
        assert_eq!(mean.points[0][4], mean.points[1][4]);
        assert_eq!(mean.points[1][4], mean.points[2][4]);
        let mut image = image_of(&[[transmittance(0.5, 0.5); 3]]);
        negative(&mut image, &options);
        let px = image.pixel(0, 0);
        assert_eq!(px[0], px[1]);
        assert_eq!(px[1], px[2]);
        assert!((px[0] - 0.28333).abs() < 1e-4, "{px:?}");
    }

    #[test]
    fn auto_color_neutralizes_a_cast_frame_and_leaves_a_neutral_one_alone() {
        // A frame whose midtones sit 0.3 of density high in red
        // and 0.3 low in blue, against a neutral base: the medians
        // are [0.8, 0.5, 0.2] around a mean of 0.5, so the balance
        // is [-1, 0, +1] stops, and applying it brings the
        // midtones to the same density in every channel.
        let base = [0.5; 3];
        let pixels: Vec<[f32; 3]> = (0..1000)
            .map(|i| {
                let d = 2.0 * i as f32 / 999.0;
                [
                    transmittance(base[0], d + 0.3),
                    transmittance(base[1], d),
                    transmittance(base[2], d - 0.3),
                ]
            })
            .collect();
        let image = image_of(&pixels);
        let balance = auto_color_balance(&image, base);
        assert!((balance[0] + 1.0).abs() < 0.05, "{balance:?}");
        assert!(balance[1].abs() < 0.05, "{balance:?}");
        assert!((balance[2] - 1.0).abs() < 0.05, "{balance:?}");
        // A neutral frame balances nothing.
        let neutral: Vec<[f32; 3]> = (0..1000)
            .map(|i| [transmittance(0.5, 2.0 * i as f32 / 999.0); 3])
            .collect();
        let image = image_of(&neutral);
        let balance = auto_color_balance(&image, base);
        assert!(balance.iter().all(|b| b.abs() < 0.05), "{balance:?}");
        // An empty picture balances nothing.
        let empty = WorkingImage::from_data(0, 0, vec![]).expect("empty");
        assert_eq!(auto_color_balance(&empty, base), [0.0; 3]);
    }

    #[test]
    fn auto_color_clamps_to_the_sliders_range() {
        // A frame 0.9 of density apart per channel would ask for
        // 3 stops; the sliders run to 2, so the balance stops
        // there instead of forcing the frame.
        let base = [0.5; 3];
        let pixels: Vec<[f32; 3]> = (0..1000)
            .map(|i| {
                let d = 2.0 * i as f32 / 999.0;
                [
                    transmittance(base[0], d + 0.9),
                    transmittance(base[1], d),
                    transmittance(base[2], d - 0.9),
                ]
            })
            .collect();
        let image = image_of(&pixels);
        let balance = auto_color_balance(&image, base);
        assert!(balance.iter().all(|b| b.abs() <= 2.0), "{balance:?}");
        assert!((balance[0] + 2.0).abs() < 0.05, "{balance:?}");
        assert!((balance[2] - 2.0).abs() < 0.05, "{balance:?}");
    }

    #[test]
    fn the_roll_auto_color_is_the_median_of_the_frames() {
        assert_eq!(
            median_balance(&[[1.0, 0.0, -1.0], [0.5, 0.2, -0.5], [2.0, -0.4, 0.0]]),
            [1.0, 0.0, -0.5]
        );
        assert_eq!(
            median_balance(&[[1.0, 0.0, 0.0], [3.0, 0.0, 0.0]]),
            [2.0, 0.0, 0.0]
        );
        assert_eq!(median_balance(&[]), [0.0; 3]);
        // A non-finite balance is not a measurement.
        assert_eq!(
            median_balance(&[[f32::NAN, 0.0, 0.0], [1.0, 0.0, 0.0]]),
            [1.0, 0.0, 0.0]
        );
    }

    #[test]
    fn resolve_falls_back_to_the_defaults_when_every_point_is_nan() {
        // No finite survivor at all: the shared points fall back
        // to the defaults, and the conversion on those points
        // leaves finite pixels, not a silent NaN frame.
        let image = image_of(&[[0.5; 3]]);
        let options = NegativeOptions {
            black: [f32::NAN; 3],
            white: [f32::NAN; 3],
            auto_black_white: false,
            black_white_linked: true,
            ..NegativeOptions::default()
        };
        let resolved = resolve(&image, &options);
        assert_eq!(resolved.black, [DEFAULT_BLACK; 3]);
        assert_eq!(resolved.white, [DEFAULT_WHITE; 3]);
        let mut image = image_of(&[[0.5; 3]]);
        let stats = negative(&mut image, &options);
        assert_eq!(stats.black, [DEFAULT_BLACK; 3]);
        assert_eq!(stats.white, [DEFAULT_WHITE; 3]);
        assert!(
            image.pixels().flatten().all(|v| v.is_finite()),
            "pixels after an all-NaN resolve: {:?}",
            image.data
        );
    }
}
