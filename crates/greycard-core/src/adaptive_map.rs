//! Adobe-style Adaptive Color transform representation:
//!
//! 1. **Profile Gain Table Map (PGTM)**: a dense 2D spatial grid of 1D
//!    log-luminance gain curves (default `128 × 96` landscape / `96 × 128`
//!    portrait × `33` entries, 12,288 local tone curves) applied in linear
//!    Rec.2020 as a pure luminance gain (`rgb *= exp2(log_gain * amount)`),
//!    preserving raw hues and full HDR headroom.
//! 2. **Three Semantic 3D RGB Lookup Tables (RGBTs)**: `33 × 33 × 33`
//!    tetrahedral 3D LUTs — **Global**, optional **Sky**, and optional
//!    **Subject** — indexed through a smooth zero-preserving log shaper
//!    covering `[-7.0, +5.0]` stops around mid grey (`0.18`), blended via
//!    compact `256 × 192` `u8` Sky and Subject masks.
//!
//! Both Stage 1 (edge-aware analytical + semantic masks) and a future
//! Stage 2 neural predictor output this exact `AdaptiveMap`. The CPU
//! reference (`AdaptiveMap::apply`) and the viewport WGSL shader evaluate
//! the same `f16`-quantized tables line-for-line.

use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use half::f16;

/// Default Adobe-scale PGTM dimensions (landscape long × short × curve
/// entries = 12,288 local tone curves).
pub const DEFAULT_PGTM_LONG: u16 = 128;
pub const DEFAULT_PGTM_SHORT: u16 = 96;
pub const DEFAULT_PGTM_ENTRIES: u16 = 33;

/// Default 3D RGBT cube resolution (`33 × 33 × 33` tetrahedral LUT).
pub const DEFAULT_RGBT_SIZE: u16 = 33;

/// Default compact semantic mask dimensions (long × short).
pub const DEFAULT_MASK_LONG: u16 = 256;
pub const DEFAULT_MASK_SHORT: u16 = 192;

/// Hard validation caps on dimensions accepted from disk.
pub const MAX_PGTM_SPATIAL: u16 = 256;
pub const MAX_PGTM_ENTRIES: u16 = 65;
pub const MAX_PGTM_CELLS: usize = 2_097_152;
pub const MAX_RGBT_SIZE: u16 = 65;
pub const MAX_MASK_DIM: u16 = 512;

/// Scene mid grey (`0.18`) and Rec.2020 luminance weights.
pub const MID_GREY: f32 = 0.18;
pub const LUMA: [f32; 3] = [0.2627, 0.6780, 0.0593];

/// Shifted-log shaper constants covering `0.0` (`-inf` stops) cleanly up
/// to `+5.0` stops (`5.76` linear) with `0.0 -> 0.0` and `5.76 -> 1.0`.
///
/// `SHAPER_EPS = MID_GREY * 2^-7 = 0.00140625`
/// `SHAPER_MAX = MID_GREY * 2^5  = 5.76`
/// `SHAPER_LOG_RANGE = log2((SHAPER_MAX + SHAPER_EPS) / SHAPER_EPS) = log2(4097.0)`
pub const SHAPER_EPS: f32 = 0.001_406_25;
pub const SHAPER_LOG_RANGE: f32 = 12.000_352;

/// Binary magic and format version for `AdaptiveMap`.
const MAGIC: &[u8; 4] = b"GCAM";
const FORMAT_VERSION: u8 = 1;
const FLAG_HAS_SKY: u8 = 1 << 0;
const FLAG_HAS_SUBJECT: u8 = 1 << 1;

/// Smooth zero-preserving shifted-log shaper: maps linear light `[0, 5.76]`
/// onto `[0, 1]` (and continues smoothly above `1.0` for HDR peaks > +5 EV).
/// Exact `0.0 -> 0.0`.
#[inline]
pub fn shaper_encode(v: f32) -> f32 {
    let x = if v.is_finite() { v.max(0.0) } else { 0.0 };
    ((x + SHAPER_EPS) / SHAPER_EPS).log2() / SHAPER_LOG_RANGE
}

/// Exact inverse of [`shaper_encode`]. Exact `0.0 -> 0.0`.
#[inline]
pub fn shaper_decode(s: f32) -> f32 {
    if !s.is_finite() || s <= 0.0 {
        return 0.0;
    }
    ((s * SHAPER_LOG_RANGE).exp2() - 1.0).max(0.0) * SHAPER_EPS
}

/// Dense 2D spatial grid of 1D log2-luminance gain curves (PGTM).
///
/// Indexed as `(y * width + x) * entries + z`, where `z` runs along
/// `shaper_encode(luma).clamp(0.0, 1.0)`. Each entry is a gain in stops
/// (`log2(gain)`), so `0.0` is an exact identity transform.
#[derive(Debug, Clone, PartialEq)]
pub struct GainGrid {
    pub width: u16,
    pub height: u16,
    pub entries: u16,
    pub log_gains: Vec<f32>,
}

impl GainGrid {
    /// An all-zero (identity) PGTM grid.
    pub fn identity(width: u16, height: u16, entries: u16) -> Self {
        let width = width.clamp(1, MAX_PGTM_SPATIAL);
        let height = height.clamp(1, MAX_PGTM_SPATIAL);
        let entries = entries.clamp(2, MAX_PGTM_ENTRIES);
        let count = usize::from(width) * usize::from(height) * usize::from(entries);
        Self {
            width,
            height,
            entries,
            log_gains: vec![0.0; count],
        }
    }

    /// Default Adobe-scale PGTM (`128 × 96 × 33` landscape, `96 × 128 × 33`
    /// portrait).
    pub fn default_for_aspect(landscape: bool) -> Self {
        let (w, h) = if landscape {
            (DEFAULT_PGTM_LONG, DEFAULT_PGTM_SHORT)
        } else {
            (DEFAULT_PGTM_SHORT, DEFAULT_PGTM_LONG)
        };
        Self::identity(w, h, DEFAULT_PGTM_ENTRIES)
    }

    #[inline]
    pub fn index(&self, x: usize, y: usize, z: usize) -> usize {
        (y * usize::from(self.width) + x) * usize::from(self.entries) + z
    }

    /// Trilinearly sample the log2 gain (in stops) at normalized spatial
    /// coordinates `(u, v)` and linear luminance `y`.
    #[inline]
    pub fn sample_log_gain(&self, u: f32, v: f32, y: f32) -> f32 {
        let w = usize::from(self.width);
        let h = usize::from(self.height);
        let n = usize::from(self.entries);
        if w == 0 || h == 0 || n == 0 || self.log_gains.len() < w * h * n {
            return 0.0;
        }
        let zn = shaper_encode(y).clamp(0.0, 1.0);
        let u = if u.is_finite() {
            u.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let v = if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let gx = u * (w.saturating_sub(1) as f32);
        let gy = v * (h.saturating_sub(1) as f32);
        let gz = zn * (n.saturating_sub(1) as f32);

        let x0 = (gx.floor() as usize).min(w - 1);
        let y0 = (gy.floor() as usize).min(h - 1);
        let z0 = (gz.floor() as usize).min(n - 1);
        let x1 = (x0 + 1).min(w - 1);
        let y1 = (y0 + 1).min(h - 1);
        let z1 = (z0 + 1).min(n - 1);

        let fx = gx - x0 as f32;
        let fy = gy - y0 as f32;
        let fz = gz - z0 as f32;

        let g = |x: usize, y: usize, z: usize| self.log_gains[(y * w + x) * n + z];
        let c00 = g(x0, y0, z0) * (1.0 - fz) + g(x0, y0, z1) * fz;
        let c10 = g(x1, y0, z0) * (1.0 - fz) + g(x1, y0, z1) * fz;
        let c01 = g(x0, y1, z0) * (1.0 - fz) + g(x0, y1, z1) * fz;
        let c11 = g(x1, y1, z0) * (1.0 - fz) + g(x1, y1, z1) * fz;
        let top = c00 + (c10 - c00) * fx;
        let bot = c01 + (c11 - c01) * fx;
        top + (bot - top) * fy
    }

    /// Rotate the spatial `(x, y)` axes clockwise by `quarters` quarter
    /// turns (`0..4`).
    pub fn turned(&self, quarters: u8) -> Self {
        let q = quarters % 4;
        if q == 0 {
            return self.clone();
        }
        let w = usize::from(self.width);
        let h = usize::from(self.height);
        let n = usize::from(self.entries);
        let (nw, nh) = if q % 2 == 1 { (h, w) } else { (w, h) };
        let mut out = vec![0.0f32; nw * nh * n];
        for y in 0..h {
            for x in 0..w {
                let (nx, ny) = match q {
                    1 => (h - 1 - y, x),
                    2 => (w - 1 - x, h - 1 - y),
                    3 => (y, w - 1 - x),
                    _ => (x, y),
                };
                let src = (y * w + x) * n;
                let dst = (ny * nw + nx) * n;
                out[dst..dst + n].copy_from_slice(&self.log_gains[src..src + n]);
            }
        }
        Self {
            width: nw as u16,
            height: nh as u16,
            entries: self.entries,
            log_gains: out,
        }
    }

    /// Quantize all log gains to IEEE 754 `f16` precision so live CPU/GPU
    /// evaluation matches the compressed `.gcap` aside bit-for-bit.
    pub fn quantize_f16(&mut self) {
        for v in &mut self.log_gains {
            let q = f16::from_f32(*v).to_f32();
            *v = if q.is_finite() { q } else { 0.0 };
        }
    }

    /// Pack log gains as pairs of `f16` bits inside `u32` words for compact
    /// GPU storage upload (`unpack2x16float` in WGSL).
    pub fn packed_f16_u32s(&self) -> Vec<u32> {
        let len = self.log_gains.len();
        let mut out = Vec::with_capacity(len.div_ceil(2));
        let mut i = 0;
        while i < len {
            let a = f16::from_f32(if self.log_gains[i].is_finite() {
                self.log_gains[i]
            } else {
                0.0
            })
            .to_bits();
            let b = if i + 1 < len && self.log_gains[i + 1].is_finite() {
                f16::from_f32(self.log_gains[i + 1]).to_bits()
            } else {
                0
            };
            out.push(u32::from(a) | (u32::from(b) << 16));
            i += 2;
        }
        out
    }
}

/// A `size × size × size` 3D RGB Lookup Table (RGBT) operating in shifted-log
/// shaper space `[0, 1]^3`, evaluated via tetrahedral interpolation.
///
/// Indexed as `(b * size + g) * size + r`.
#[derive(Debug, Clone, PartialEq)]
pub struct RgbTable3d {
    pub size: u16,
    pub data: Vec<[f32; 3]>,
}

impl RgbTable3d {
    /// An exact identity 3D RGBT (`size^3`).
    pub fn identity(size: u16) -> Self {
        let size = size.clamp(2, MAX_RGBT_SIZE);
        let n = usize::from(size);
        let denom = (n - 1) as f32;
        let mut data = Vec::with_capacity(n * n * n);
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    data.push([r as f32 / denom, g as f32 / denom, b as f32 / denom]);
                }
            }
        }
        Self { size, data }
    }

    /// Evaluate the 3D RGBT at shaper-space coordinates `rgb` in `[0, 1]^3`
    /// using tetrahedral interpolation (matching `greycard_core::lut::Lut3d`
    /// and `viewport.wgsl`).
    #[inline]
    pub fn sample(&self, rgb: [f32; 3]) -> [f32; 3] {
        let n = usize::from(self.size);
        if n < 2 || self.data.len() < n * n * n {
            return rgb;
        }
        let top = (n - 1) as f32;
        let pr = rgb[0].clamp(0.0, 1.0) * top;
        let pg = rgb[1].clamp(0.0, 1.0) * top;
        let pb = rgb[2].clamp(0.0, 1.0) * top;

        let ir = (pr.floor() as usize).min(n - 1);
        let ig = (pg.floor() as usize).min(n - 1);
        let ib = (pb.floor() as usize).min(n - 1);
        let fr = pr - ir as f32;
        let fg = pg - ig as f32;
        let fb = pb - ib as f32;

        let at = |r: usize, g: usize, b: usize| -> [f32; 3] {
            let r = r.min(n - 1);
            let g = g.min(n - 1);
            let b = b.min(n - 1);
            self.data[(b * n + g) * n + r]
        };

        let c000 = at(ir, ig, ib);
        let (er, eg, eb) = if fr > fg {
            if fg > fb {
                let c100 = at(ir + 1, ig, ib);
                let c110 = at(ir + 1, ig + 1, ib);
                let c111 = at(ir + 1, ig + 1, ib + 1);
                (sub3(c100, c000), sub3(c110, c100), sub3(c111, c110))
            } else if fr > fb {
                let c100 = at(ir + 1, ig, ib);
                let c101 = at(ir + 1, ig, ib + 1);
                let c111 = at(ir + 1, ig + 1, ib + 1);
                (sub3(c100, c000), sub3(c111, c101), sub3(c101, c100))
            } else {
                let c001 = at(ir, ig, ib + 1);
                let c101 = at(ir + 1, ig, ib + 1);
                let c111 = at(ir + 1, ig + 1, ib + 1);
                (sub3(c101, c001), sub3(c111, c101), sub3(c001, c000))
            }
        } else if fb > fg {
            let c001 = at(ir, ig, ib + 1);
            let c011 = at(ir, ig + 1, ib + 1);
            let c111 = at(ir + 1, ig + 1, ib + 1);
            (sub3(c111, c011), sub3(c011, c001), sub3(c001, c000))
        } else if fb > fr {
            let c010 = at(ir, ig + 1, ib);
            let c011 = at(ir, ig + 1, ib + 1);
            let c111 = at(ir + 1, ig + 1, ib + 1);
            (sub3(c111, c011), sub3(c010, c000), sub3(c011, c010))
        } else {
            let c010 = at(ir, ig + 1, ib);
            let c110 = at(ir + 1, ig + 1, ib);
            let c111 = at(ir + 1, ig + 1, ib + 1);
            (sub3(c110, c010), sub3(c010, c000), sub3(c111, c110))
        };

        [
            c000[0] + fr * er[0] + fg * eg[0] + fb * eb[0],
            c000[1] + fr * er[1] + fg * eg[1] + fb * eb[1],
            c000[2] + fr * er[2] + fg * eg[2] + fb * eb[2],
        ]
    }

    /// Quantize all LUT nodes to IEEE 754 `f16` precision.
    pub fn quantize_f16(&mut self) {
        for px in &mut self.data {
            for v in px.iter_mut() {
                let q = f16::from_f32(*v).to_f32();
                *v = if q.is_finite() { q } else { 0.0 };
            }
        }
    }
}

#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// Compact `u8` spatial mask (`256 × 192` landscape / `192 × 256` portrait)
/// embedded inside an [`AdaptiveMap`] to blend Sky and Subject RGBTs.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactMask {
    pub width: u16,
    pub height: u16,
    pub data: Vec<u8>,
}

impl CompactMask {
    pub fn empty(width: u16, height: u16) -> Self {
        let w = width.clamp(1, MAX_MASK_DIM);
        let h = height.clamp(1, MAX_MASK_DIM);
        Self {
            width: w,
            height: h,
            data: vec![0; usize::from(w) * usize::from(h)],
        }
    }

    /// Bilinearly sample the mask at normalized `(u, v)` in `0..=1`,
    /// returning a probability in `0.0..=1.0`.
    #[inline]
    pub fn sample(&self, u: f32, v: f32) -> f32 {
        let w = usize::from(self.width);
        let h = usize::from(self.height);
        if w == 0 || h == 0 || self.data.len() < w * h {
            return 0.0;
        }
        let u = if u.is_finite() {
            u.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let v = if v.is_finite() {
            v.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let gx = u * (w.saturating_sub(1) as f32);
        let gy = v * (h.saturating_sub(1) as f32);
        let x0 = (gx.floor() as usize).min(w - 1);
        let y0 = (gy.floor() as usize).min(h - 1);
        let x1 = (x0 + 1).min(w - 1);
        let y1 = (y0 + 1).min(h - 1);
        let fx = gx - x0 as f32;
        let fy = gy - y0 as f32;
        let at = |x: usize, y: usize| f32::from(self.data[y * w + x]) / 255.0;
        let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
        let bot = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
        top + (bot - top) * fy
    }

    /// Rotate clockwise by `quarters` quarter turns (`0..4`).
    pub fn turned(&self, quarters: u8) -> Self {
        let q = quarters % 4;
        if q == 0 {
            return self.clone();
        }
        let w = usize::from(self.width);
        let h = usize::from(self.height);
        let (nw, nh) = if q % 2 == 1 { (h, w) } else { (w, h) };
        let mut out = vec![0u8; nw * nh];
        for y in 0..h {
            for x in 0..w {
                let (nx, ny) = match q {
                    1 => (h - 1 - y, x),
                    2 => (w - 1 - x, h - 1 - y),
                    3 => (y, w - 1 - x),
                    _ => (x, y),
                };
                out[ny * nw + nx] = self.data[y * w + x];
            }
        }
        Self {
            width: nw as u16,
            height: nh as u16,
            data: out,
        }
    }
}

/// Complete Adobe-style Adaptive Color transform:
/// - `pgtm`: `128 × 96 × 33` local luminance gain curves (tone)
/// - `global_rgbt`: `33³` global 3D color lookup table
/// - `sky_rgbt` + `sky_mask`: optional `33³` Sky 3D LUT + `256 × 192` mask
/// - `subject_rgbt` + `subject_mask`: optional `33³` Subject 3D LUT + `256 × 192` mask
#[derive(Debug, Clone, PartialEq)]
pub struct AdaptiveMap {
    pub pgtm: GainGrid,
    pub global_rgbt: RgbTable3d,
    pub sky_rgbt: Option<RgbTable3d>,
    pub subject_rgbt: Option<RgbTable3d>,
    pub sky_mask: Option<CompactMask>,
    pub subject_mask: Option<CompactMask>,
}

impl AdaptiveMap {
    /// An exact identity AdaptiveMap (zero PGTM gains, identity Global RGBT,
    /// no semantic Sky/Subject layers).
    pub fn identity(landscape: bool) -> Self {
        Self {
            pgtm: GainGrid::default_for_aspect(landscape),
            global_rgbt: RgbTable3d::identity(DEFAULT_RGBT_SIZE),
            sky_rgbt: None,
            subject_rgbt: None,
            sky_mask: None,
            subject_mask: None,
        }
    }

    /// Quantize PGTM and all present RGBTs to `f16` precision so live CPU
    /// and GPU rendering match the serialized aside bit-for-bit.
    pub fn quantize_f16(&mut self) {
        self.pgtm.quantize_f16();
        self.global_rgbt.quantize_f16();
        if let Some(lut) = &mut self.sky_rgbt {
            lut.quantize_f16();
        }
        if let Some(lut) = &mut self.subject_rgbt {
            lut.quantize_f16();
        }
    }

    /// Rotate all spatial structures (PGTM, Sky mask, Subject mask)
    /// clockwise by `quarters` quarter turns (`0..4`).
    pub fn turned(&self, quarters: u8) -> Self {
        let q = quarters % 4;
        if q == 0 {
            return self.clone();
        }
        Self {
            pgtm: self.pgtm.turned(q),
            global_rgbt: self.global_rgbt.clone(),
            sky_rgbt: self.sky_rgbt.clone(),
            subject_rgbt: self.subject_rgbt.clone(),
            sky_mask: self.sky_mask.as_ref().map(|m| m.turned(q)),
            subject_mask: self.subject_mask.as_ref().map(|m| m.turned(q)),
        }
    }

    /// Apply this Adaptive Color map to linear Rec.2020 pixel `rgb` at
    /// normalized coordinates `(u, v)` with strength `amount` (`0.0..=2.0`).
    ///
    /// 1. **PGTM tone pass**: `rgb *= exp2(clamp(pgtm(u, v, Y) * a, -4, 4))`
    /// 2. **Semantic 3D RGBT color pass**: smooth log-shaper encoding ->
    ///    tetrahedral lookup in Global (and optional Sky / Subject) RGBTs ->
    ///    convex mask blend of shaper residuals -> scale by `a` -> decode.
    ///
    /// Pure black stays pure black (`0 -> 0`), `amount <= 0` returns `rgb`
    /// unchanged, and HDR highlights above `+5` stops stay unclipped.
    #[inline]
    pub fn apply(&self, u: f32, v: f32, rgb: [f32; 3], amount: f32) -> [f32; 3] {
        if !amount.is_finite() || amount <= 0.0 {
            return rgb;
        }
        let a = amount.min(2.0);
        let rgb = [
            if rgb[0].is_finite() {
                rgb[0].max(0.0)
            } else {
                0.0
            },
            if rgb[1].is_finite() {
                rgb[1].max(0.0)
            } else {
                0.0
            },
            if rgb[2].is_finite() {
                rgb[2].max(0.0)
            } else {
                0.0
            },
        ];
        let y = LUMA[0] * rgb[0] + LUMA[1] * rgb[1] + LUMA[2] * rgb[2];
        if y <= 1e-7 && rgb[0] <= 1e-7 && rgb[1] <= 1e-7 && rgb[2] <= 1e-7 {
            return rgb;
        }

        // 1. PGTM pure luminance gain (preserves hue).
        let log_gain = (self.pgtm.sample_log_gain(u, v, y) * a).clamp(-4.0, 4.0);
        let gain = log_gain.exp2();
        let toned = [rgb[0] * gain, rgb[1] * gain, rgb[2] * gain];

        // 2. Semantic 3D RGBTs in smooth shifted-log shaper space.
        let s_raw = [
            shaper_encode(toned[0]),
            shaper_encode(toned[1]),
            shaper_encode(toned[2]),
        ];
        let s_clamped = [
            s_raw[0].clamp(0.0, 1.0),
            s_raw[1].clamp(0.0, 1.0),
            s_raw[2].clamp(0.0, 1.0),
        ];

        let g_out = self.global_rgbt.sample(s_clamped);
        let mut delta = sub3(g_out, s_clamped);

        let w_subj = match (&self.subject_rgbt, &self.subject_mask) {
            (Some(_), Some(m)) => m.sample(u, v),
            _ => 0.0,
        };
        let w_sky_raw = match (&self.sky_rgbt, &self.sky_mask) {
            (Some(_), Some(m)) => m.sample(u, v),
            _ => 0.0,
        };
        // Subject takes priority over sky where masks overlap.
        let w_sky = w_sky_raw * (1.0 - w_subj);
        let w_global = (1.0 - w_subj - w_sky).max(0.0);

        if w_subj > 0.0 || w_sky > 0.0 {
            let mut acc = [
                delta[0] * w_global,
                delta[1] * w_global,
                delta[2] * w_global,
            ];
            if w_sky > 0.0
                && let Some(lut) = &self.sky_rgbt
            {
                let d = sub3(lut.sample(s_clamped), s_clamped);
                for k in 0..3 {
                    acc[k] += d[k] * w_sky;
                }
            }
            if w_subj > 0.0
                && let Some(lut) = &self.subject_rgbt
            {
                let d = sub3(lut.sample(s_clamped), s_clamped);
                for k in 0..3 {
                    acc[k] += d[k] * w_subj;
                }
            }
            delta = acc;
        }

        let s_out = [
            (s_raw[0] + delta[0] * a).max(0.0),
            (s_raw[1] + delta[1] * a).max(0.0),
            (s_raw[2] + delta[2] * a).max(0.0),
        ];
        [
            shaper_decode(s_out[0]),
            shaper_decode(s_out[1]),
            shaper_decode(s_out[2]),
        ]
    }

    /// Encode this `AdaptiveMap` as a zlib-compressed binary blob (`f16`
    /// PGTM + `f16` RGBTs + `u8` semantic masks).
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        let pgtm_expected = usize::from(self.pgtm.width)
            * usize::from(self.pgtm.height)
            * usize::from(self.pgtm.entries);
        if self.pgtm.log_gains.len() != pgtm_expected {
            return Err("PGTM log_gains length mismatch".into());
        }
        let n = usize::from(self.global_rgbt.size);
        let rgbt_expected = n * n * n;
        if self.global_rgbt.data.len() != rgbt_expected {
            return Err("Global RGBT length mismatch".into());
        }

        let has_sky = self.sky_rgbt.is_some() && self.sky_mask.is_some();
        let has_subject = self.subject_rgbt.is_some() && self.subject_mask.is_some();

        let (mask_w, mask_h) = if let Some(m) = has_sky
            .then_some(self.sky_mask.as_ref())
            .flatten()
            .or_else(|| has_subject.then_some(self.subject_mask.as_ref()).flatten())
        {
            (m.width, m.height)
        } else {
            (0u16, 0u16)
        };
        if has_sky {
            let lut = self.sky_rgbt.as_ref().unwrap();
            let m = self.sky_mask.as_ref().unwrap();
            if lut.size != self.global_rgbt.size || lut.data.len() != rgbt_expected {
                return Err("Sky RGBT size mismatch".into());
            }
            if m.width != mask_w
                || m.height != mask_h
                || m.data.len() != usize::from(mask_w) * usize::from(mask_h)
            {
                return Err("Sky mask dimension mismatch".into());
            }
        }
        if has_subject {
            let lut = self.subject_rgbt.as_ref().unwrap();
            let m = self.subject_mask.as_ref().unwrap();
            if lut.size != self.global_rgbt.size || lut.data.len() != rgbt_expected {
                return Err("Subject RGBT size mismatch".into());
            }
            if m.width != mask_w
                || m.height != mask_h
                || m.data.len() != usize::from(mask_w) * usize::from(mask_h)
            {
                return Err("Subject mask dimension mismatch".into());
            }
        }

        let mut payload = Vec::new();
        for &v in &self.pgtm.log_gains {
            let bits = f16::from_f32(if v.is_finite() { v } else { 0.0 }).to_bits();
            payload.extend_from_slice(&bits.to_le_bytes());
        }
        let push_rgbt = |buf: &mut Vec<u8>, lut: &RgbTable3d| {
            for px in &lut.data {
                for &v in px {
                    let bits = f16::from_f32(if v.is_finite() { v } else { 0.0 }).to_bits();
                    buf.extend_from_slice(&bits.to_le_bytes());
                }
            }
        };
        push_rgbt(&mut payload, &self.global_rgbt);
        if has_sky {
            push_rgbt(&mut payload, self.sky_rgbt.as_ref().unwrap());
        }
        if has_subject {
            push_rgbt(&mut payload, self.subject_rgbt.as_ref().unwrap());
        }
        if has_sky {
            payload.extend_from_slice(&self.sky_mask.as_ref().unwrap().data);
        }
        if has_subject {
            payload.extend_from_slice(&self.subject_mask.as_ref().unwrap().data);
        }

        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(&payload)
            .map_err(|e| format!("compress adaptive map: {e}"))?;
        let compressed = encoder
            .finish()
            .map_err(|e| format!("finish adaptive map compression: {e}"))?;

        let mut flags = 0u8;
        if has_sky {
            flags |= FLAG_HAS_SKY;
        }
        if has_subject {
            flags |= FLAG_HAS_SUBJECT;
        }

        let mut out = Vec::with_capacity(18 + compressed.len());
        out.extend_from_slice(MAGIC);
        out.push(FORMAT_VERSION);
        out.push(flags);
        out.extend_from_slice(&self.pgtm.width.to_le_bytes());
        out.extend_from_slice(&self.pgtm.height.to_le_bytes());
        out.extend_from_slice(&self.pgtm.entries.to_le_bytes());
        out.extend_from_slice(&self.global_rgbt.size.to_le_bytes());
        out.extend_from_slice(&mask_w.to_le_bytes());
        out.extend_from_slice(&mask_h.to_le_bytes());
        out.extend_from_slice(&compressed);
        Ok(out)
    }

    /// Decode a binary blob produced by [`Self::to_bytes`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        const HEADER_LEN: usize = 18;
        if bytes.len() < HEADER_LEN {
            return Err("adaptive map is truncated".into());
        }
        if &bytes[0..4] != MAGIC {
            return Err("not an adaptive map file".into());
        }
        if bytes[4] != FORMAT_VERSION {
            return Err(format!("unsupported adaptive map version {}", bytes[4]));
        }
        let flags = bytes[5];
        let has_sky = (flags & FLAG_HAS_SKY) != 0;
        let has_subject = (flags & FLAG_HAS_SUBJECT) != 0;
        let pw = u16::from_le_bytes([bytes[6], bytes[7]]);
        let ph = u16::from_le_bytes([bytes[8], bytes[9]]);
        let pn = u16::from_le_bytes([bytes[10], bytes[11]]);
        let rgbt_size = u16::from_le_bytes([bytes[12], bytes[13]]);
        let mw = u16::from_le_bytes([bytes[14], bytes[15]]);
        let mh = u16::from_le_bytes([bytes[16], bytes[17]]);

        if pw == 0
            || ph == 0
            || pn < 2
            || pw > MAX_PGTM_SPATIAL
            || ph > MAX_PGTM_SPATIAL
            || pn > MAX_PGTM_ENTRIES
        {
            return Err(format!("invalid PGTM dimensions {pw}x{ph}x{pn}"));
        }
        let pgtm_count = usize::from(pw) * usize::from(ph) * usize::from(pn);
        if pgtm_count > MAX_PGTM_CELLS {
            return Err(format!("PGTM exceeds cell limit ({pgtm_count})"));
        }
        if !(2..=MAX_RGBT_SIZE).contains(&rgbt_size) {
            return Err(format!("invalid RGBT size {rgbt_size}"));
        }
        if (has_sky || has_subject)
            && (mw == 0 || mh == 0 || mw > MAX_MASK_DIM || mh > MAX_MASK_DIM)
        {
            return Err(format!("invalid semantic mask dimensions {mw}x{mh}"));
        }

        let rgbt_count = usize::from(rgbt_size) * usize::from(rgbt_size) * usize::from(rgbt_size);
        let rgbt_tables = 1 + usize::from(has_sky) + usize::from(has_subject);
        let mask_count = usize::from(mw) * usize::from(mh);
        let mask_tables = usize::from(has_sky) + usize::from(has_subject);

        let pgtm_bytes = pgtm_count * 2;
        let rgbt_bytes_each = rgbt_count * 3 * 2;
        let expected_bytes = pgtm_bytes + rgbt_tables * rgbt_bytes_each + mask_tables * mask_count;

        let mut decoder = ZlibDecoder::new(&bytes[HEADER_LEN..]);
        let mut raw = Vec::with_capacity(expected_bytes);
        decoder
            .by_ref()
            .take((expected_bytes + 1) as u64)
            .read_to_end(&mut raw)
            .map_err(|e| format!("decompress adaptive map: {e}"))?;
        if raw.len() != expected_bytes {
            return Err(format!(
                "adaptive map payload length {} != expected {expected_bytes}",
                raw.len()
            ));
        }

        let mut at = 0usize;
        let mut log_gains = Vec::with_capacity(pgtm_count);
        for pair in raw[at..at + pgtm_bytes].as_chunks::<2>().0 {
            let v = f16::from_bits(u16::from_le_bytes(*pair)).to_f32();
            if !v.is_finite() {
                return Err("PGTM contains non-finite value".into());
            }
            log_gains.push(v);
        }
        at += pgtm_bytes;

        let read_rgbt = |slice: &[u8]| -> Result<RgbTable3d, String> {
            let mut data = Vec::with_capacity(rgbt_count);
            for chunk in slice.as_chunks::<6>().0 {
                let r = f16::from_bits(u16::from_le_bytes([chunk[0], chunk[1]])).to_f32();
                let g = f16::from_bits(u16::from_le_bytes([chunk[2], chunk[3]])).to_f32();
                let b = f16::from_bits(u16::from_le_bytes([chunk[4], chunk[5]])).to_f32();
                if !r.is_finite() || !g.is_finite() || !b.is_finite() {
                    return Err("RGBT contains non-finite value".into());
                }
                data.push([r, g, b]);
            }
            Ok(RgbTable3d {
                size: rgbt_size,
                data,
            })
        };

        let global_rgbt = read_rgbt(&raw[at..at + rgbt_bytes_each])?;
        at += rgbt_bytes_each;
        let sky_rgbt = if has_sky {
            let lut = read_rgbt(&raw[at..at + rgbt_bytes_each])?;
            at += rgbt_bytes_each;
            Some(lut)
        } else {
            None
        };
        let subject_rgbt = if has_subject {
            let lut = read_rgbt(&raw[at..at + rgbt_bytes_each])?;
            at += rgbt_bytes_each;
            Some(lut)
        } else {
            None
        };
        let sky_mask = if has_sky {
            let data = raw[at..at + mask_count].to_vec();
            at += mask_count;
            Some(CompactMask {
                width: mw,
                height: mh,
                data,
            })
        } else {
            None
        };
        let subject_mask = if has_subject {
            let data = raw[at..at + mask_count].to_vec();
            Some(CompactMask {
                width: mw,
                height: mh,
                data,
            })
        } else {
            None
        };

        Ok(Self {
            pgtm: GainGrid {
                width: pw,
                height: ph,
                entries: pn,
                log_gains,
            },
            global_rgbt,
            sky_rgbt,
            subject_rgbt,
            sky_mask,
            subject_mask,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shaper_round_trips_and_preserves_zero_and_hdr() {
        assert_eq!(shaper_encode(0.0), 0.0);
        assert_eq!(shaper_decode(0.0), 0.0);
        for v in [0.0002f32, 0.01, 0.18, 1.0, 5.76, 12.0] {
            let back = shaper_decode(shaper_encode(v));
            assert!((back - v).abs() <= v * 1e-5 + 1e-6, "{v} -> {back}");
        }
    }

    #[test]
    fn identity_map_leaves_pixels_unchanged() {
        let mut map = AdaptiveMap::identity(true);
        map.quantize_f16();
        let px = [0.42, 0.18, 0.09];
        for amount in [0.0, 0.5, 1.0, 2.0] {
            let out = map.apply(0.37, 0.61, px, amount);
            for k in 0..3 {
                assert!((out[k] - px[k]).abs() < 2e-3, "{out:?} vs {px:?}");
            }
        }
        assert_eq!(map.apply(0.5, 0.5, [0.0; 3], 1.0), [0.0; 3]);
    }

    #[test]
    fn pgtm_scales_luminance_preserving_hue_and_amount() {
        let mut map = AdaptiveMap {
            pgtm: GainGrid::identity(4, 4, 8),
            global_rgbt: RgbTable3d::identity(5),
            sky_rgbt: None,
            subject_rgbt: None,
            sky_mask: None,
            subject_mask: None,
        };
        map.pgtm.log_gains.fill(1.0); // +1 EV everywhere
        let px = [0.30, 0.15, 0.06];
        let a0 = map.apply(0.5, 0.5, px, 0.0);
        let a1 = map.apply(0.5, 0.5, px, 1.0);
        let a2 = map.apply(0.5, 0.5, px, 2.0);
        assert_eq!(a0, px);
        for k in 0..3 {
            assert!((a1[k] - px[k] * 2.0).abs() < 1e-4, "{a1:?}");
            assert!((a2[k] - px[k] * 4.0).abs() < 2e-4, "{a2:?}");
        }
    }

    #[test]
    fn semantic_rgbt_blends_sky_and_subject_with_subject_priority() {
        let mut map = AdaptiveMap {
            pgtm: GainGrid::identity(2, 2, 4),
            global_rgbt: RgbTable3d::identity(5),
            sky_rgbt: Some({
                let mut lut = RgbTable3d::identity(5);
                // Sky LUT shifts blue up
                for px in &mut lut.data {
                    px[2] = (px[2] + 0.08).min(1.0);
                }
                lut
            }),
            subject_rgbt: Some({
                let mut lut = RgbTable3d::identity(5);
                // Subject LUT shifts red up
                for px in &mut lut.data {
                    px[0] = (px[0] + 0.08).min(1.0);
                }
                lut
            }),
            sky_mask: Some(CompactMask {
                width: 4,
                height: 4,
                data: vec![255; 16],
            }),
            subject_mask: Some({
                let mut data = vec![0u8; 16];
                // Bottom half is subject
                for y in 2..4 {
                    for x in 0..4 {
                        data[y * 4 + x] = 255;
                    }
                }
                CompactMask {
                    width: 4,
                    height: 4,
                    data,
                }
            }),
        };
        map.quantize_f16();
        let px = [0.18, 0.18, 0.18];
        let sky_out = map.apply(0.5, 0.1, px, 1.0);
        let subj_out = map.apply(0.5, 0.9, px, 1.0);
        assert!(
            sky_out[2] > sky_out[0] * 1.3,
            "sky should boost blue: {sky_out:?}"
        );
        assert!(
            subj_out[0] > subj_out[2] * 1.3,
            "subject should take priority and boost red: {subj_out:?}"
        );
    }

    #[test]
    fn binary_codec_and_turns_round_trip() {
        let mut map = AdaptiveMap {
            pgtm: GainGrid::identity(16, 12, 9),
            global_rgbt: RgbTable3d::identity(9),
            sky_rgbt: Some(RgbTable3d::identity(9)),
            subject_rgbt: None,
            sky_mask: Some(CompactMask {
                width: 16,
                height: 12,
                data: (0..192).map(|i| (i % 256) as u8).collect(),
            }),
            subject_mask: None,
        };
        for y in 0..12 {
            for x in 0..16 {
                for z in 0..9 {
                    let idx = map.pgtm.index(x, y, z);
                    map.pgtm.log_gains[idx] = (x as f32 - 8.0) * 0.05 + (y as f32 - 6.0) * 0.03;
                }
            }
        }
        map.quantize_f16();
        let bytes = map.to_bytes().unwrap();
        let decoded = AdaptiveMap::from_bytes(&bytes).unwrap();
        assert_eq!(map, decoded);

        // 90 degrees clockwise: source (u, v) -> turned (1 - v, u).
        let t1 = map.turned(1);
        assert_eq!((t1.pgtm.width, t1.pgtm.height), (12, 16));
        let u = 0.25;
        let v = 0.6;
        let px = [0.22, 0.16, 0.12];
        let a = map.apply(u, v, px, 1.0);
        let b = t1.apply(1.0 - v, u, px, 1.0);
        for k in 0..3 {
            assert!((a[k] - b[k]).abs() < 1e-4, "{a:?} vs {b:?}");
        }
        assert_eq!(map.turned(1).turned(1).turned(1).turned(1), map);
        assert!(AdaptiveMap::from_bytes(b"short").is_err());
    }
}
