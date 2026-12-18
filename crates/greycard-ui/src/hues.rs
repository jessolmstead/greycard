//! The hues of the frame as shown, for the color mixer under the
//! Studio themes: how much of the picture lies at each hue, drawn over
//! the mixer's swatches so the band to reach for shows before one is
//! touched (D22).

/// Bins round the hue circle, 5° each, the first starting at red.
pub(crate) const BINS: usize = 72;

/// A pixel's chroma, 0 to 1, under which it counts as grey: a 1/32
/// step between its largest and smallest channel.
const GREY: f32 = 1.0 / 32.0;

/// How much of `rgba`, 8 bits a channel and 4 bytes a pixel as the
/// navigator's picture is, lies at each hue: each pixel weighed by its
/// chroma, so greys count for nothing and a saturated color for most,
/// then scaled so the fullest bin is 1. All zeros for a picture with
/// no color in it, or none at all.
pub(crate) fn hue_bins(rgba: &[u8]) -> [f32; BINS] {
    let mut bins = [0f32; BINS];
    for &[r, g, b, _] in rgba.as_chunks::<4>().0 {
        let [r, g, b] = [r, g, b].map(|v| v as f32 / 255.0);
        let max = r.max(g).max(b);
        let chroma = max - r.min(g).min(b);
        if chroma < GREY {
            continue;
        }
        // The hue in sixths of the circle, 0 to 6, from red.
        let sixths = if max == r {
            ((g - b) / chroma).rem_euclid(6.0)
        } else if max == g {
            (b - r) / chroma + 2.0
        } else {
            (r - g) / chroma + 4.0
        };
        let i = ((sixths / 6.0 * BINS as f32) as usize).min(BINS - 1);
        bins[i] += chroma;
    }
    let top = bins.iter().copied().fold(0.0, f32::max);
    if top > 0.0 {
        for v in &mut bins {
            *v /= top;
        }
    }
    bins
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(pixels: &[[u8; 3]]) -> Vec<u8> {
        pixels
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect()
    }

    #[test]
    fn a_red_picture_fills_the_first_bin_alone() {
        let bins = hue_bins(&picture(&[[255, 0, 0]; 4]));
        assert_eq!(bins[0], 1.0);
        assert!(bins[1..].iter().all(|&v| v == 0.0));
    }

    #[test]
    fn green_and_blue_land_a_third_and_two_thirds_round() {
        let bins = hue_bins(&picture(&[[0, 255, 0], [0, 0, 255]]));
        assert_eq!(bins[BINS / 3], 1.0);
        assert_eq!(bins[2 * BINS / 3], 1.0);
        assert_eq!(bins.iter().filter(|&&v| v > 0.0).count(), 2);
    }

    #[test]
    fn greys_count_for_nothing() {
        let bins = hue_bins(&picture(&[
            [128, 128, 128],
            [0, 0, 0],
            [255, 255, 255],
            [100, 102, 101],
        ]));
        assert!(bins.iter().all(|&v| v == 0.0));
        assert!(hue_bins(&[]).iter().all(|&v| v == 0.0));
    }

    #[test]
    fn a_pale_color_weighs_less_than_a_saturated_one() {
        // An orange at full chroma and a pale blue at a quarter of it.
        let bins = hue_bins(&picture(&[[255, 128, 0], [191, 191, 255]]));
        let orange = (30.0 / 360.0 * BINS as f32) as usize;
        let blue = (240.0 / 360.0 * BINS as f32) as usize;
        assert_eq!(bins[orange], 1.0);
        assert!((bins[blue] - 64.0 / 255.0).abs() < 1e-3, "{}", bins[blue]);
    }
}
