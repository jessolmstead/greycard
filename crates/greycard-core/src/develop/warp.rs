//! A DNG's `OpcodeList3` corrections on the demosaiced picture, run in
//! file order: `GainMap` and `FixVignetteRadial` for lens shading, and
//! `WarpRectilinear` / `WarpRectilinear2` for distortion and (with a
//! set of coefficients per plane) lateral chromatic aberration.
//!
//! `FixVignetteRadial` scales each pixel by its radial polynomial in
//! the same active-area coordinates, normalized to the farthest corner
//! and capped at each channel's clip like `GainMap`. For warps, each
//! output pixel is mapped to where the picture as taken has it and read
//! there, bilinear between the four samples around it. The mapping is
//! the specification's `WarpRectilinear` formula, read as: pixels at
//! their whole coordinates in the image the list runs on (the active
//! area), the center at its relative position over that image's bounds,
//! the radius relative to the farthest corner and held at 1, the read
//! held to the picture's edge. Consecutive warps are one map, each pixel
//! traced back through every warp and read once; bilinear is our
//! choice, as the lens correction's is.

use rayon::prelude::*;

use crate::develop::gain_map::{MapPlacement, apply_gain_maps_rgb};
use crate::opcodes::{GainMap, PostOp, VignetteRadial, Warp, WarpPlane};
use crate::raw::{RawFrame, Rect, SensorLayout};

/// Where a buffer sits in the image the warps are defined over, in the
/// buffer's own pixels: a binned buffer's pixel stands for a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WarpPlacement {
    /// The image's coordinates of the buffer's first pixel.
    pub x: f64,
    pub y: f64,
    /// The image's size.
    pub image_width: f64,
    pub image_height: f64,
}

impl WarpPlacement {
    /// The placement of a buffer binned by `bin` from the crop `area`
    /// places: a binned pixel sits at the middle of its block.
    pub fn binned(area: MapPlacement, bin: usize) -> Self {
        let bin = bin.max(1) as f64;
        let middle = (bin - 1.0) / 2.0;
        Self {
            x: (area.x as f64 + middle) / bin,
            y: (area.y as f64 + middle) / bin,
            image_width: area.image_width as f64 / bin,
            image_height: area.image_height as f64 / bin,
        }
    }
}

/// Where the frame's crop sits in the area its `OpcodeList3` opcodes
/// are measured in, or `None` when it has none, or (which no camera
/// writes) a crop reaching outside that area, said in the log.
pub fn area_of(frame: &RawFrame) -> Option<MapPlacement> {
    if frame.dng.post.is_empty() {
        return None;
    }
    let crop = frame.effective_crop();
    let area = frame.dng.opcode_area.unwrap_or(Rect {
        x: 0,
        y: 0,
        width: frame.width,
        height: frame.height,
    });
    if crop.x < area.x || crop.y < area.y {
        log::warn!("DNG warps left undone: the crop {crop:?} is outside {area:?}");
        return None;
    }
    Some(MapPlacement {
        x: crop.x - area.x,
        y: crop.y - area.y,
        image_width: area.width,
        image_height: area.height,
    })
}

/// The frame's `OpcodeList3` as its demosaiced RGB takes it. A
/// monochrome frame's three channels are its one plane: a gain map on
/// that plane goes on all three, and one on any other plane, which the
/// file does not have, is left (our reading).
pub fn post_ops_of(frame: &RawFrame) -> std::borrow::Cow<'_, [PostOp]> {
    if frame.layout != SensorLayout::Monochrome {
        return std::borrow::Cow::Borrowed(&frame.dng.post);
    }
    let ops = frame.dng.post.iter().filter_map(|op| match op {
        PostOp::GainMap(map) if map.plane != 0 || map.planes == 0 => {
            log::debug!("DNG OpcodeList3: a gain map past a monochrome frame's plane, left");
            None
        }
        PostOp::GainMap(map) => Some(PostOp::GainMap(on_every_channel(map))),
        op => Some(op.clone()),
    });
    std::borrow::Cow::Owned(ops.collect())
}

/// `ops` as a develop runs them: whole with `shading`, else without
/// their gain maps and radial vignettes, the file's shading left as
/// shot and its warps kept ([`crate::develop::DevelopSettings::file_shading`]).
pub fn shaded(ops: &[PostOp], shading: bool) -> std::borrow::Cow<'_, [PostOp]> {
    if shading || !ops.iter().any(PostOp::is_shading) {
        return std::borrow::Cow::Borrowed(ops);
    }
    std::borrow::Cow::Owned(ops.iter().filter(|op| !op.is_shading()).cloned().collect())
}

/// `map`'s first plane on all three channels.
fn on_every_channel(map: &GainMap) -> GainMap {
    GainMap {
        planes: 3,
        map_planes: 1,
        gains: map
            .gains
            .iter()
            .step_by(map.map_planes.max(1) as usize)
            .copied()
            .collect(),
        ..map.clone()
    }
}

/// The warps, in order, on interleaved RGB `rgb` of `width` by
/// `height`, placed in their image by `at`: one resample, each pixel's
/// source traced back through the warps from the last to the first.
pub fn apply_warps(
    rgb: &mut Vec<f32>,
    width: usize,
    height: usize,
    at: WarpPlacement,
    warps: &[Warp],
) {
    if !warps.is_empty() {
        *rgb = warp_rgb(rgb, width, height, at, warps);
    }
}

/// Multiply `OpcodeList3`'s `FixVignetteRadial` polynomial into
/// demosaiced camera RGB (`rgb`, 3 interleaved channels a pixel,
/// `width` pixels a row), binned by `bin` from the full-size crop `at`
/// places in the active area. Each channel is held within
/// `0..=limit[plane]`, and a sample already at its limit stays there
/// whatever the radial gain, matching [`apply_gain_maps_rgb`].
pub fn apply_vignette_radial_rgb(
    rgb: &mut [f32],
    width: usize,
    at: MapPlacement,
    bin: usize,
    limit: [f32; 3],
    vig: &VignetteRadial,
) {
    if width == 0
        || at.image_width == 0
        || at.image_height == 0
        || vig.is_identity()
        || !vig.center_x.is_finite()
        || !vig.center_y.is_finite()
    {
        return;
    }
    let bin = bin.max(1);
    let bin_f = bin as f64;
    let half_bin = 0.5 * bin_f;
    let w_img = at.image_width as f64;
    let h_img = at.image_height as f64;
    let cx = vig.center_x * w_img;
    let cy = vig.center_y * h_img;
    let far_x = cx.max(w_img - cx);
    let far_y = cy.max(h_img - cy);
    let inv_m = 1.0 / far_x.hypot(far_y).max(f64::MIN_POSITIVE);
    let dx2: Vec<f64> = (0..width)
        .map(|x| {
            let px = at.x as f64 + x as f64 * bin_f + half_bin;
            let dx = (px - cx) * inv_m;
            dx * dx
        })
        .collect();
    let tops: [f32; 3] = std::array::from_fn(|c| {
        if limit[c].is_finite() {
            limit[c].max(0.0)
        } else {
            f32::MAX
        }
    });
    rgb.par_chunks_mut(width * 3)
        .enumerate()
        .for_each(|(y, row)| {
            let py = at.y as f64 + y as f64 * bin_f + half_bin;
            let dy = (py - cy) * inv_m;
            let dy2 = dy * dy;
            for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let r2 = (dx2[x] + dy2).min(1.0);
                let g = vig.gain(r2);
                let gain = if g.is_nan() {
                    1.0
                } else {
                    g.clamp(0.0, f32::MAX as f64) as f32
                };
                for (s, &top) in px.iter_mut().zip(&tops) {
                    *s = if *s >= top {
                        top
                    } else {
                        (*s * gain).clamp(0.0, top)
                    };
                }
            }
        });
}

/// Apply `OpcodeList3`'s gain maps, radial vignettes, and warps in file
/// order on interleaved camera RGB (`rgb` of `width` by `height`),
/// binned by `bin` from the full-size crop `area` places in the active
/// area. Consecutive warps are traced together in one resample.
pub fn apply_post_ops(
    rgb: &mut Vec<f32>,
    width: usize,
    height: usize,
    area: MapPlacement,
    bin: usize,
    limit: [f32; 3],
    ops: &[PostOp],
) {
    let at = WarpPlacement::binned(area, bin);
    let mut warps: Vec<Warp> = Vec::new();
    for op in ops {
        match op {
            PostOp::Warp(w) => warps.push(w.clone()),
            PostOp::GainMap(map) => {
                if !warps.is_empty() {
                    apply_warps(rgb, width, height, at, &warps);
                    warps.clear();
                }
                apply_gain_maps_rgb(rgb, width, area, bin, limit, std::slice::from_ref(map));
            }
            PostOp::VignetteRadial(vig) => {
                if !warps.is_empty() {
                    apply_warps(rgb, width, height, at, &warps);
                    warps.clear();
                }
                apply_vignette_radial_rgb(rgb, width, area, bin, limit, vig);
            }
        }
    }
    if !warps.is_empty() {
        apply_warps(rgb, width, height, at, &warps);
    }
}

/// The warps, in order, of interleaved RGB: a new picture of the same
/// size, read once.
pub fn warp_rgb(
    rgb: &[f32],
    width: usize,
    height: usize,
    at: WarpPlacement,
    warps: &[Warp],
) -> Vec<f32> {
    let warps: Vec<&Warp> = warps.iter().filter(|w| !w.planes.is_empty()).collect();
    if width == 0
        || height == 0
        || warps.is_empty()
        || at.image_width <= 0.0
        || at.image_height <= 0.0
    {
        return rgb.to_vec();
    }
    let geometries: Vec<Geometry> = warps.iter().map(|w| Geometry::new(at, w)).collect();
    let shared = warps.iter().all(|w| w.planes.len() == 1);
    // A plane no warp moves is copied, not resampled: the round trip
    // through the center is not exact in floats.
    let identity = WarpPlane::identity();
    let moves = |p: &WarpPlane| p.radial != identity.radial || p.tangential != identity.tangential;
    let moved: [bool; 3] = std::array::from_fn(|c| warps.iter().any(|w| moves(w.plane(c))));
    let (w_max, h_max) = ((width - 1) as f64, (height - 1) as f64);
    // The source of (x, y) for plane `c`: through the last warp, then
    // each before it, held to the picture as each warp's read is.
    let trace = |x: usize, y: usize, c: usize| -> (f64, f64) {
        let mut p = (x as f64, y as f64);
        for (warp, g) in warps.iter().zip(&geometries).rev() {
            let (sx, sy) = g.source(p.0, p.1, warp.plane(c), warp.reciprocal);
            p = (sx.clamp(0.0, w_max), sy.clamp(0.0, h_max));
        }
        p
    };
    let mut out = vec![0.0f32; rgb.len()];
    out.par_chunks_mut(width * 3)
        .enumerate()
        .for_each(|(y, row)| {
            let source = &rgb[y * width * 3..(y + 1) * width * 3];
            for (x, px) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                let one = shared.then(|| trace(x, y, 0));
                for (c, v) in px.iter_mut().enumerate() {
                    *v = if !moved[c] {
                        source[x * 3 + c]
                    } else {
                        let (sx, sy) = one.unwrap_or_else(|| trace(x, y, c));
                        bilinear(rgb, width, height, c, sx, sy)
                    };
                }
            }
        });
    out
}

/// The warp's center and scale in the buffer's placement.
struct Geometry {
    at: WarpPlacement,
    cx: f64,
    cy: f64,
    radius: f64,
    short: bool,
}

impl Geometry {
    fn new(at: WarpPlacement, warp: &Warp) -> Self {
        let cx = warp.center_x * at.image_width;
        let cy = warp.center_y * at.image_height;
        let far_x = cx.max(at.image_width - cx);
        let far_y = cy.max(at.image_height - cy);
        Self {
            at,
            cx,
            cy,
            radius: far_x.hypot(far_y).max(f64::MIN_POSITIVE),
            short: warp.planes.iter().all(short_radial),
        }
    }

    /// Where the buffer's point (`x`, `y`) is read from, in the
    /// buffer's coordinates.
    fn source(&self, x: f64, y: f64, plane: &WarpPlane, reciprocal: bool) -> (f64, f64) {
        let dx = (x + self.at.x - self.cx) / self.radius;
        let dy = (y + self.at.y - self.cy) / self.radius;
        let rr = (dx * dx + dy * dy).min(1.0);
        let ratio = ratio(plane, rr, reciprocal, self.short);
        let [kt0, kt1] = plane.tangential;
        let tan_x = kt1 * (rr + 2.0 * dx * dx) + 2.0 * kt0 * dx * dy;
        let tan_y = kt0 * (rr + 2.0 * dy * dy) + 2.0 * kt1 * dx * dy;
        let sx = self.cx + self.radius * (dx * ratio + tan_x) - self.at.x;
        let sy = self.cy + self.radius * (dy * ratio + tan_y) - self.at.y;
        if sx.is_finite() && sy.is_finite() {
            (sx, sy)
        } else {
            (x, y)
        }
    }
}

fn short_radial(plane: &WarpPlane) -> bool {
    plane.radial[7..].iter().all(|&k| k == 0.0)
}

/// The radial polynomial's ratio of source to corrected radius at the
/// squared radius `rr`, the radius held to the plane's valid range.
fn ratio(plane: &WarpPlane, rr: f64, reciprocal: bool, short: bool) -> f64 {
    let (lo, hi) = plane.valid;
    let r = rr.clamp(lo * lo, hi * hi).sqrt();
    // WarpRectilinear only uses powers through six. Keep the order of
    // the remaining terms, including the zero coefficients between them.
    let poly = if short {
        plane.radial[..7]
            .iter()
            .rev()
            .fold(0.0, |acc, k| acc * r + k)
    } else {
        plane.radial.iter().rev().fold(0.0, |acc, k| acc * r + k)
    };
    if reciprocal { 1.0 / poly } else { poly }
}

/// Plane `c` of interleaved RGB read at (`x`, `y`), bilinear, held to
/// the picture's edge.
fn bilinear(rgb: &[f32], width: usize, height: usize, c: usize, x: f64, y: f64) -> f32 {
    let x = x.clamp(0.0, (width - 1) as f64);
    let y = y.clamp(0.0, (height - 1) as f64);
    let (x0, y0) = (x.floor() as usize, y.floor() as usize);
    let (x1, y1) = ((x0 + 1).min(width - 1), (y0 + 1).min(height - 1));
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let at = |x: usize, y: usize| rgb[(y * width + x) * 3 + c];
    let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * fx;
    let bottom = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * fx;
    top + (bottom - top) * fy
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opcodes::RADIAL_TERMS;

    fn whole(width: usize, height: usize) -> WarpPlacement {
        WarpPlacement {
            x: 0.0,
            y: 0.0,
            image_width: width as f64,
            image_height: height as f64,
        }
    }

    fn radial(terms: &[(usize, f64)]) -> WarpPlane {
        let mut plane = WarpPlane::identity();
        plane.radial = [0.0; RADIAL_TERMS];
        for &(power, k) in terms {
            plane.radial[power] = k;
        }
        plane
    }

    fn warp(planes: Vec<WarpPlane>) -> Warp {
        Warp {
            planes,
            center_x: 0.5,
            center_y: 0.5,
            reciprocal: false,
        }
    }

    /// A ramp in x on red, in y on green, and their sum on blue.
    fn ramps(width: usize, height: usize) -> Vec<f32> {
        (0..height)
            .flat_map(|y| (0..width).flat_map(move |x| [x as f32, y as f32, (x + y) as f32]))
            .collect()
    }

    #[test]
    fn short_and_long_warps_match_the_full_polynomial() {
        for last in 6..RADIAL_TERMS {
            let mut plane = radial(&[
                (0, 1.0),
                (1, 0.01),
                (2, -0.125),
                (3, -0.02),
                (4, 0.03125),
                (5, 0.003),
                (last, -0.015625),
            ]);
            assert_eq!(short_radial(&plane), last == 6);
            plane.valid = (0.15, 0.9);
            for rr in [0.0_f64, 0.17, 0.64, 1.0] {
                let (lo, hi) = plane.valid;
                let r = rr.clamp(lo * lo, hi * hi).sqrt();
                let full = plane.radial.iter().rev().fold(0.0, |acc, k| acc * r + k);
                assert_eq!(
                    ratio(&plane, rr, false, short_radial(&plane)).to_bits(),
                    full.to_bits()
                );
                assert_eq!(
                    ratio(&plane, rr, true, short_radial(&plane)).to_bits(),
                    (1.0 / full).to_bits()
                );
            }
        }
    }

    #[test]
    fn a_higher_term_in_blue_keeps_the_full_warp() {
        let mut lens = warp(vec![
            WarpPlane::identity(),
            WarpPlane::identity(),
            radial(&[(0, 1.0), (14, 1.0)]),
        ]);
        lens.reciprocal = true;
        let out = warp_rgb(&ramps(8, 6), 8, 6, whole(8, 6), &[lens]);
        // At the corner r = 1, so blue reads halfway to (4, 3).
        assert_eq!(&out[..3], &[0.0, 0.0, 3.5]);
    }

    /// The identity moves nothing, to the bit.
    #[test]
    fn the_identity_moves_nothing() {
        let (w, h) = (9, 7);
        let rgb = ramps(w, h);
        let out = warp_rgb(
            &rgb,
            w,
            h,
            whole(w, h),
            &[warp(vec![WarpPlane::identity()])],
        );
        assert_eq!(out, rgb);
    }

    /// A constant ratio of one half reads every pixel from halfway to the
    /// center: on a ramp the value is the center's plus half the offset,
    /// exactly, since bilinear is exact on a ramp.
    #[test]
    fn a_ratio_of_a_half_reads_halfway_to_the_center() {
        let (w, h) = (10, 8);
        let rgb = ramps(w, h);
        let out = warp_rgb(&rgb, w, h, whole(w, h), &[warp(vec![radial(&[(0, 0.5)])])]);
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                let sx = 5.0 + (x as f32 - 5.0) * 0.5;
                let sy = 4.0 + (y as f32 - 4.0) * 0.5;
                assert!((out[i] - sx).abs() < 1e-5, "{x},{y}: {} {sx}", out[i]);
                assert!((out[i + 1] - sy).abs() < 1e-5);
                assert!((out[i + 2] - sx - sy).abs() < 1e-4);
            }
        }
    }

    /// The polynomial is in the radius relative to the farthest corner:
    /// with f(r) = 1 + r^2, a corner pixel reads from twice as far out,
    /// held at the edge, and the center does not move.
    #[test]
    fn the_radius_is_relative_to_the_farthest_corner() {
        let (w, h) = (8, 6);
        let at = whole(w, h);
        let g = Geometry::new(at, &warp(vec![radial(&[(0, 1.0), (2, 1.0)])]));
        let plane = radial(&[(0, 1.0), (2, 1.0)]);
        assert_eq!(g.radius, 5.0);
        assert_eq!(g.source(4.0, 3.0, &plane, false), (4.0, 3.0));
        // The pixel at (0, 0) is 4 and 3 off the center, r = 1.
        assert_eq!(g.source(0.0, 0.0, &plane, false), (-4.0, -3.0));
        // A reciprocal of the same polynomial reads from halfway.
        assert_eq!(g.source(0.0, 0.0, &plane, true), (2.0, 1.5));
    }

    /// The tangential terms as the specification's formula has them:
    /// kt1 moves along x by r^2 + 2 dx^2, kt0 along y by r^2 + 2 dy^2.
    #[test]
    fn the_tangential_terms_move_along_their_own_axes() {
        let (w, h) = (8, 6);
        let mut plane = WarpPlane::identity();
        plane.tangential = [0.0, 0.1];
        let g = Geometry::new(whole(w, h), &warp(vec![plane.clone()]));
        // dx = 0.8, dy = 0 at (8, 3): r^2 = 0.64, tan_x = 0.1 * 1.92.
        let (sx, sy) = g.source(8.0, 3.0, &plane, false);
        assert!((sx - (8.0 + 5.0 * 0.192)).abs() < 1e-12, "{sx}");
        assert!((sy - 3.0).abs() < 1e-12, "{sy}");
    }

    /// A set a plane moves each plane by its own: red scaled, green and
    /// blue left.
    #[test]
    fn three_sets_move_each_plane_by_its_own() {
        let (w, h) = (10, 8);
        let rgb = ramps(w, h);
        let sets = vec![
            radial(&[(0, 0.5)]),
            WarpPlane::identity(),
            WarpPlane::identity(),
        ];
        let out = warp_rgb(&rgb, w, h, whole(w, h), &[warp(sets)]);
        let i = 3; // (1, 0)
        assert!((out[i] - 3.0).abs() < 1e-5, "{}", out[i]);
        assert_eq!(out[i + 1], rgb[i + 1]);
        assert_eq!(out[i + 2], rgb[i + 2]);
    }

    /// A crop warps as the same part of the whole: placed by its corner,
    /// its pixels are the whole's, away from the edge the crop clamps.
    #[test]
    fn a_crop_warps_as_its_part_of_the_whole() {
        let (w, h) = (24, 18);
        let rgb = ramps(w, h);
        let lens = warp(vec![radial(&[(0, 0.97), (2, 0.05), (4, -0.02)])]);
        let full = warp_rgb(&rgb, w, h, whole(w, h), std::slice::from_ref(&lens));
        let (cx, cy, cw, ch) = (3, 2, 18, 14);
        let crop: Vec<f32> = (cy..cy + ch)
            .flat_map(|y| rgb[(y * w + cx) * 3..(y * w + cx + cw) * 3].to_vec())
            .collect();
        let at = WarpPlacement {
            x: cx as f64,
            y: cy as f64,
            ..whole(w, h)
        };
        let out = warp_rgb(&crop, cw, ch, at, std::slice::from_ref(&lens));
        for y in 3..ch - 3 {
            for x in 3..cw - 3 {
                for c in 0..3 {
                    let a = out[(y * cw + x) * 3 + c];
                    let b = full[((y + cy) * w + x + cx) * 3 + c];
                    assert!((a - b).abs() < 1e-4, "{x},{y},{c}: {a} {b}");
                }
            }
        }
    }

    /// A bin of two places its pixels at the middle of their blocks, so
    /// a binned ramp warps as the full one does, scaled.
    #[test]
    fn a_binned_buffer_sits_at_its_blocks_middles() {
        let area = MapPlacement {
            x: 2,
            y: 4,
            image_width: 100,
            image_height: 80,
        };
        let at = WarpPlacement::binned(area, 2);
        assert_eq!((at.x, at.y), (1.25, 2.25));
        assert_eq!((at.image_width, at.image_height), (50.0, 40.0));
        assert_eq!(WarpPlacement::binned(area, 1).x, 2.0);
    }

    /// Two warps are one resample that traces each pixel through the
    /// second and then the first: on a ramp of pixel coordinates the
    /// same as running them one after the other to a hundredth of a
    /// pixel (the second's read of the first's picture interpolates a
    /// map that is not linear, which the trace does not), and a
    /// per-plane set is traced for its own plane.
    #[test]
    fn two_warps_read_once_as_one_after_the_other() {
        let (w, h) = (20, 16);
        let rgb = ramps(w, h);
        let mut first = warp(vec![radial(&[(0, 0.9), (2, 0.08)])]);
        first.center_x = 0.45;
        let second = warp(vec![
            radial(&[(0, 0.95)]),
            WarpPlane::identity(),
            radial(&[(0, 1.02), (4, -0.03)]),
        ]);
        let both = [first.clone(), second.clone()];
        let once = warp_rgb(&rgb, w, h, whole(w, h), &both);
        let step = warp_rgb(&rgb, w, h, whole(w, h), std::slice::from_ref(&first));
        let twice = warp_rgb(&step, w, h, whole(w, h), std::slice::from_ref(&second));
        for (i, (a, b)) in once.iter().zip(&twice).enumerate() {
            assert!((a - b).abs() < 1e-2, "{i}: {a} {b}");
        }
        let mut applied = rgb.clone();
        apply_warps(&mut applied, w, h, whole(w, h), &both);
        assert_eq!(applied, once);
    }

    /// A polynomial that reaches zero is a source at infinity, which
    /// reads the pixel where it is rather than a NaN.
    #[test]
    fn a_degenerate_polynomial_leaves_the_pixel() {
        let (w, h) = (6, 6);
        let rgb = ramps(w, h);
        let mut lens = warp(vec![radial(&[(0, 0.0)])]);
        lens.reciprocal = true;
        let out = warp_rgb(&rgb, w, h, whole(w, h), &[lens]);
        assert!(out.iter().all(|v| v.is_finite()));
    }

    /// `apply_post_ops` runs `OpcodeList3` gain maps and warps in list
    /// order, so a warp-then-map list applies the gain map in warped
    /// coordinates rather than before the warp.
    #[test]
    fn post_ops_run_in_list_order() {
        let (w, h) = (16, 16);
        let rgb = vec![0.4f32; w * h * 3];
        let map =
            crate::opcodes::even_map(
                w as u32,
                h as u32,
                2,
                2,
                |v, _| {
                    if v == 1 { 2.0 } else { 1.0 }
                },
            );
        let lens = warp(vec![radial(&[(0, 0.8), (2, 0.15)])]);
        let area = MapPlacement {
            x: 0,
            y: 0,
            image_width: w,
            image_height: h,
        };

        let mut map_then_warp = rgb.clone();
        apply_post_ops(
            &mut map_then_warp,
            w,
            h,
            area,
            1,
            [2.0; 3],
            &[PostOp::GainMap(map.clone()), PostOp::Warp(lens.clone())],
        );

        let mut warp_then_map = rgb;
        apply_post_ops(
            &mut warp_then_map,
            w,
            h,
            area,
            1,
            [2.0; 3],
            &[PostOp::Warp(lens), PostOp::GainMap(map)],
        );

        let max_diff = map_then_warp
            .iter()
            .zip(&warp_then_map)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(max_diff > 0.02, "expected order to matter: {max_diff}");
    }

    /// A monochrome frame's RGB is its one plane three times: a gain map
    /// on plane 0 goes on all three, not on channel 0 alone, and stays
    /// neutral; one on a plane the file does not have is left. Any other
    /// frame takes its list as the file has it.
    #[test]
    fn a_monochrome_frames_map_goes_on_every_channel() {
        let mut frame = crate::develop::tests::flat_frame();
        let mut first = crate::opcodes::even_map(4, 4, 2, 2, |v, h| 1.0 + (v + 2 * h) as f32 * 0.1);
        // Two planes in the map: the monochrome reading takes plane 0's.
        first.map_planes = 2;
        first.gains = first.gains.iter().flat_map(|g| [*g, 9.0]).collect();
        let mut past = crate::opcodes::even_map(4, 4, 1, 1, |_, _| 3.0);
        past.plane = 1;
        frame.dng.post = vec![PostOp::GainMap(first.clone()), PostOp::GainMap(past)];
        assert_eq!(post_ops_of(&frame).as_ref(), frame.dng.post.as_slice());

        frame.layout = SensorLayout::Monochrome;
        let ops = post_ops_of(&frame);
        assert_eq!(ops.len(), 1, "the map past the plane is left");
        let mut rgb = vec![0.5f32; 4 * 4 * 3];
        let area = area_of(&frame).unwrap();
        apply_post_ops(&mut rgb, 4, 4, area, 1, [2.0; 3], &ops);
        let mut alone = vec![0.5f32; 4 * 4 * 3];
        first.map_planes = 1;
        first.gains = first.gains.iter().step_by(2).copied().collect();
        apply_post_ops(
            &mut alone,
            4,
            4,
            area,
            1,
            [2.0; 3],
            &[PostOp::GainMap(first)],
        );
        assert!(alone.iter().any(|v| *v > 0.55), "the map lifts");
        for (px, want) in rgb.chunks(3).zip(alone.chunks(3)) {
            assert!(px.iter().all(|v| *v == want[0]), "{px:?} for {}", want[0]);
        }
    }

    /// `apply_vignette_radial_rgb` evaluates the DNG radial polynomial
    /// at pixel centers, stays symmetric around `(0.5, 0.5)`, handles
    /// off-center optical axes, crops, binning, highlight ceilings, and
    /// negative polynomial dips, and is stripped by `shaded(_, false)`.
    #[test]
    fn vignette_radial_scales_by_radius_and_respects_crop_bin_and_limit() {
        let (w, h) = (16, 12);
        let vig = VignetteRadial {
            k: [1.0, 0.5, -0.25, 0.1, 0.05],
            center_x: 0.5,
            center_y: 0.5,
        };
        let area = MapPlacement {
            x: 0,
            y: 0,
            image_width: w,
            image_height: h,
        };
        let mut rgb = vec![0.25f32; w * h * 3];
        apply_vignette_radial_rgb(&mut rgb, w, area, 1, [2.0; 3], &vig);

        let at = |buf: &[f32], bw: usize, x: usize, y: usize| buf[(y * bw + x) * 3];
        // Four corners are symmetric and brighter than the center.
        let tl = at(&rgb, w, 0, 0);
        let tr = at(&rgb, w, w - 1, 0);
        let bl = at(&rgb, w, 0, h - 1);
        let br = at(&rgb, w, w - 1, h - 1);
        let mid = at(&rgb, w, w / 2, h / 2);
        assert!((tl - tr).abs() < 1e-6 && (tl - bl).abs() < 1e-6 && (tl - br).abs() < 1e-6);
        assert!(tl > mid && mid > 0.25, "corner {tl}, mid {mid}");

        // Exact check at corner (0, 0): pixel center (0.5, 0.5), cx=8, cy=6, m=hypot(8, 6)=10.
        let r2 = ((0.5f64 - 8.0) / 10.0).powi(2) + ((0.5f64 - 6.0) / 10.0).powi(2);
        let want_tl = (0.25 * vig.gain(r2)) as f32;
        assert!((tl - want_tl).abs() < 1e-6, "got {tl}, want {want_tl}");

        // A cropped sub-buffer takes the exact gains of its place in the active area.
        let crop_area = MapPlacement {
            x: 3,
            y: 2,
            image_width: w,
            image_height: h,
        };
        let mut crop = vec![0.25f32; 6 * 5 * 3];
        apply_vignette_radial_rgb(&mut crop, 6, crop_area, 1, [2.0; 3], &vig);
        for y in 0..5 {
            for x in 0..6 {
                assert!(
                    (at(&crop, 6, x, y) - at(&rgb, w, x + 3, y + 2)).abs() < 1e-6,
                    "({x}, {y})"
                );
            }
        }

        // Binned by 2 samples each 2x2 block at its center (e.g. (0, 0) -> (1.0, 1.0)).
        let mut binned = vec![0.25f32; (w / 2) * (h / 2) * 3];
        apply_vignette_radial_rgb(&mut binned, w / 2, area, 2, [2.0; 3], &vig);
        let r2_b = ((1.0f64 - 8.0) / 10.0).powi(2) + ((1.0f64 - 6.0) / 10.0).powi(2);
        let want_b = (0.25 * vig.gain(r2_b)) as f32;
        assert!(
            (at(&binned, w / 2, 0, 0) - want_b).abs() < 1e-6,
            "got {}, want {want_b}",
            at(&binned, w / 2, 0, 0)
        );

        // Off-center optical axis: farther corner gets larger gain than nearer corner.
        let off_vig = VignetteRadial {
            k: [1.0, 0.0, 0.0, 0.0, 0.0],
            center_x: 0.25,
            center_y: 0.25,
        };
        let mut off_rgb = vec![0.25f32; w * h * 3];
        apply_vignette_radial_rgb(&mut off_rgb, w, area, 1, [2.0; 3], &off_vig);
        assert!(at(&off_rgb, w, w - 1, h - 1) > at(&off_rgb, w, 0, 0));

        // Clipped samples stay at limit even when polynomial dips negative; unclipped clamps to 0.
        let dip = VignetteRadial {
            k: [-5.0, 0.0, 0.0, 0.0, 0.0],
            center_x: 0.5,
            center_y: 0.5,
        };
        let mut mix = [1.0, 0.5, 1.0].repeat(w * h);
        apply_vignette_radial_rgb(&mut mix, w, area, 1, [1.0, 1.0, 1.0], &dip);
        assert_eq!(mix[0], 1.0, "clipped R stays clipped");
        assert_eq!(mix[1], 0.0, "negative gain clamps unclipped G to 0");
        assert_eq!(mix[2], 1.0, "clipped B stays clipped");

        // `shaded(_, false)` leaves out VignetteRadial while keeping Warp.
        let lens = warp(vec![radial(&[(0, 0.9), (2, 0.1)])]);
        let ops = vec![
            PostOp::VignetteRadial(vig.clone()),
            PostOp::Warp(lens.clone()),
        ];
        assert_eq!(shaded(&ops, true).as_ref(), ops.as_slice());
        assert_eq!(shaded(&ops, false).as_ref(), &[PostOp::Warp(lens.clone())]);

        // Overflowing f64 polynomial stays continuous (saturates to limit / 0)
        // and a non-finite center is a no-op.
        let huge_pos = VignetteRadial {
            k: [1.7e308, 1.7e308, 0.0, 0.0, 0.0],
            center_x: 0.5,
            center_y: 0.5,
        };
        let mut sat = vec![0.25f32; w * h * 3];
        apply_vignette_radial_rgb(&mut sat, w, area, 1, [2.0; 3], &huge_pos);
        assert_eq!(sat[0], 2.0);
        let huge_neg = VignetteRadial {
            k: [-1.7e308, -1.7e308, 0.0, 0.0, 0.0],
            center_x: 0.5,
            center_y: 0.5,
        };
        let mut zeroed = vec![0.25f32; w * h * 3];
        apply_vignette_radial_rgb(&mut zeroed, w, area, 1, [2.0; 3], &huge_neg);
        assert_eq!(zeroed[0], 0.0);
        let bad_center = VignetteRadial {
            k: [1.0, 0.0, 0.0, 0.0, 0.0],
            center_x: f64::NAN,
            center_y: 0.5,
        };
        let mut untouched = vec![0.25f32; w * h * 3];
        apply_vignette_radial_rgb(&mut untouched, w, area, 1, [2.0; 3], &bad_center);
        assert!(untouched.iter().all(|&v| v == 0.25));

        // `apply_post_ops` preserves list order between VignetteRadial and Warp.
        let mut vig_then_warp = vec![0.4f32; w * h * 3];
        apply_post_ops(
            &mut vig_then_warp,
            w,
            h,
            area,
            1,
            [2.0; 3],
            &[
                PostOp::VignetteRadial(vig.clone()),
                PostOp::Warp(lens.clone()),
            ],
        );
        let mut warp_then_vig = vec![0.4f32; w * h * 3];
        apply_post_ops(
            &mut warp_then_vig,
            w,
            h,
            area,
            1,
            [2.0; 3],
            &[PostOp::Warp(lens), PostOp::VignetteRadial(vig.clone())],
        );
        let max_diff = vig_then_warp
            .iter()
            .zip(&warp_then_vig)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(max_diff > 0.01, "expected order to matter: {max_diff}");

        // Monochrome frames keep VignetteRadial through `post_ops_of` and stay neutral.
        let mut mono = crate::develop::tests::flat_frame();
        mono.layout = SensorLayout::Monochrome;
        mono.dng.post = vec![PostOp::VignetteRadial(vig)];
        let mono_ops = post_ops_of(&mono);
        assert_eq!(mono_ops.len(), 1);
        let mut mono_rgb = vec![0.25f32; 4 * 4 * 3];
        apply_post_ops(
            &mut mono_rgb,
            4,
            4,
            area_of(&mono).unwrap(),
            1,
            [2.0; 3],
            &mono_ops,
        );
        assert!(mono_rgb.iter().any(|&v| v > 0.3));
        assert!(mono_rgb.chunks(3).all(|p| p[0] == p[1] && p[1] == p[2]));
    }
}
