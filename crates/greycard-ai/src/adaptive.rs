//! Stage 1 Adaptive Color generator: builds an Adobe-style [`AdaptiveMap`]
//! from the developed linear Rec.2020 scene and optional semantic masks
//! (`Subject` BiRefNet, `Sky` EoMT-S + gate, `People` SAM 3):
//!
//! 1. **Edge-aware `128 × 96 × 33` Profile Gain Table Map (PGTM)**
//!    (landscape `128×96`, portrait `96×128` = 12,288 local tone curves):
//!    uses a fast self-guided filter on log-luminance so dark foregrounds
//!    lift and bright highlights/skies recover along sharp object edges
//!    with zero halos, with per-curve monotonicity enforcement.
//! 2. **Per-hue Oklab `33 × 33 × 33` 3D RGB Lookup Tables (RGBTs)**:
//!    - **Global RGBT**: scene-adaptive vibrance, natural foliage/sky-blue
//!      refinement, skin-tone hue guard, and subtle tonal color harmony.
//!    - **Sky RGBT** (when sky mask present): deepens washed-out blue skies
//!      while preserving crisp white clouds and enriching sunset hues.
//!    - **Subject RGBT** (when subject/person mask present): healthy skin
//!      protection and crisp subject color separation from the background.
//! 3. **Compact `256 × 192` `u8` Sky & Subject masks** packed right inside
//!    the self-contained `.greycard/<raw>.adaptive.gcap` aside.
//!
//! A future Stage 2 neural predictor can output the exact same
//! [`AdaptiveMap`] with zero renderer or sidecar changes.

use greycard_core::RgbSpace;
use greycard_core::adaptive_map::{
    AdaptiveMap, CompactMask, DEFAULT_MASK_LONG, DEFAULT_MASK_SHORT, DEFAULT_PGTM_ENTRIES,
    DEFAULT_PGTM_LONG, DEFAULT_PGTM_SHORT, DEFAULT_RGBT_SIZE, GainGrid, LUMA, MID_GREY, RgbTable3d,
    shaper_decode, shaper_encode,
};
use greycard_core::color::{CAT, WORKING_SPACE};
use greycard_core::image::WorkingImage;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;

use crate::image::{Mask, Rgb8};
use crate::registry::{ADAPTIVE_COLOR, Model, SAM3, SKY};
use crate::runtime::{self, Error, Loaded, Provider, Result as RuntimeResult};
use crate::sam3::{self, Presets, Sam3};
use crate::sky::{self, Sky};
use crate::store::Store;
use crate::subject::{self, Subject};

/// Input side of the MIT-Adobe FiveK `Image-Adaptive-3DLUT` classifier CNN.
pub const FIVEK_INPUT_SIDE: usize = 256;
const FIVEK_LUT_MAGIC: &[u8; 8] = b"IAD3DLUT";
const FIVEK_LUT_DIM: usize = 33;
const FIVEK_NUM_LUTS: usize = 3;

/// Loaded MIT-Adobe FiveK `Image-Adaptive-3DLUT` (Zeng et al., TPAMI 2020):
/// lightweight ~1.08 MB CNN weight predictor + three learned 33×33×33 sRGB
/// basis LUTs (~1.29 MB).
pub struct AdaptiveLut {
    loaded: Loaded,
    basis_luts: Vec<f32>,
}

impl AdaptiveLut {
    /// Load the FiveK classifier ONNX session and basis LUTs from `store`.
    pub fn load(store: &Store, providers: &[Provider]) -> RuntimeResult<Self> {
        if !store.have(&ADAPTIVE_COLOR) {
            return Err(Error::Missing(ADAPTIVE_COLOR.name));
        }
        let onnx_path = store.path(&ADAPTIVE_COLOR, &ADAPTIVE_COLOR.files[0]);
        let luts_path = store.path(&ADAPTIVE_COLOR, &ADAPTIVE_COLOR.files[1]);
        let basis_luts = parse_basis_luts(&luts_path).map_err(Error::Shape)?;
        let remember = runtime::Remembered {
            store_root: store.root(),
            model: ADAPTIVE_COLOR.id,
            hash: ADAPTIVE_COLOR.files[0].sha256,
        };
        let loaded = runtime::open(
            &onnx_path,
            GraphOptimizationLevel::Level3,
            providers,
            Some(remember),
            |s| {
                let zeros = Tensor::from_array((
                    [1usize, 3, FIVEK_INPUT_SIDE, FIVEK_INPUT_SIDE],
                    vec![0.0f32; 3 * FIVEK_INPUT_SIDE * FIVEK_INPUT_SIDE],
                ))?;
                s.run(ort::inputs!["input" => zeros])?;
                Ok(())
            },
        )?;
        Ok(Self { loaded, basis_luts })
    }

    pub fn provider(&self) -> Provider {
        self.loaded.provider
    }

    /// Predict the 3 basis blending weights from a `3 × 256 × 256` planar
    /// sRGB `[0, 1]` preview and fuse the three `33³` basis LUTs into one
    /// image-adaptive sRGB `RgbTable3d`.
    pub fn predict_srgb_lut(&mut self, planes: Vec<f32>) -> RuntimeResult<(RgbTable3d, [f32; 3])> {
        let expected = 3 * FIVEK_INPUT_SIDE * FIVEK_INPUT_SIDE;
        if planes.len() != expected {
            return Err(Error::Shape(format!(
                "fivek input len {} != {expected}",
                planes.len()
            )));
        }
        let input = Tensor::from_array(([1usize, 3, FIVEK_INPUT_SIDE, FIVEK_INPUT_SIDE], planes))?;
        let outputs = self.loaded.session.run(ort::inputs!["input" => input])?;
        let (shape, weights) = outputs["weights"].try_extract_tensor::<f32>()?;
        if weights.len() != FIVEK_NUM_LUTS {
            return Err(Error::Shape(format!("fivek weights shape {shape}")));
        }
        if weights.iter().any(|v| !v.is_finite()) {
            return Err(Error::Implausible("fivek weights are not finite".into()));
        }
        let w = [weights[0], weights[1], weights[2]];
        let lut = fuse_basis_luts(&self.basis_luts, w);
        Ok((lut, w))
    }
}

/// Parse the 24-byte `IAD3DLUT` header and `3 × 3 × 33³` little-endian `f32`
/// basis LUT payload (`image_adaptive_3dlut_luts_srgb.bin`).
pub fn parse_basis_luts(path: &std::path::Path) -> std::result::Result<Vec<f32>, String> {
    use std::io::Read;
    let expected_vals = FIVEK_NUM_LUTS * 3 * FIVEK_LUT_DIM * FIVEK_LUT_DIM * FIVEK_LUT_DIM;
    let expected_bytes = 24 + expected_vals * 4;
    let file = std::fs::File::open(path).map_err(|e| format!("reading fivek basis LUTs: {e}"))?;
    let meta_len = file
        .metadata()
        .map_err(|e| format!("stat fivek basis LUTs: {e}"))?
        .len();
    if meta_len != expected_bytes as u64 {
        return Err(format!(
            "fivek basis LUTs size {meta_len} != expected {expected_bytes}"
        ));
    }
    let mut bytes = Vec::with_capacity(expected_bytes);
    file.take(expected_bytes as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("reading fivek basis LUTs: {e}"))?;
    if bytes.len() != expected_bytes {
        return Err(format!(
            "fivek basis LUTs size {} != expected {expected_bytes}",
            bytes.len()
        ));
    }
    if &bytes[0..8] != FIVEK_LUT_MAGIC {
        return Err("fivek basis LUTs: bad magic".into());
    }
    let ver = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
    let dim = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let n_luts = u32::from_le_bytes(bytes[16..20].try_into().unwrap()) as usize;
    if ver != 1 || dim != FIVEK_LUT_DIM || n_luts != FIVEK_NUM_LUTS {
        return Err(format!(
            "fivek basis LUTs: unsupported header ver={ver} dim={dim} n_luts={n_luts}"
        ));
    }
    let mut vals = Vec::with_capacity(expected_vals);
    for &chunk in bytes[24..].as_chunks::<4>().0 {
        let v = f32::from_le_bytes(chunk);
        vals.push(if v.is_finite() { v } else { 0.0 });
    }
    Ok(vals)
}

/// Fuse the 3 basis LUTs (`[lut, c, b, g, r]`) with `weights` into a `33³`
/// sRGB `RgbTable3d` (`[b, g, r]` -> `[R, G, B]` in `[0, 1]`).
pub fn fuse_basis_luts(basis: &[f32], weights: [f32; 3]) -> RgbTable3d {
    let n = FIVEK_LUT_DIM;
    let cube = n * n * n;
    let stride_lut = 3 * cube;
    let mut data = Vec::with_capacity(cube);
    for idx in 0..cube {
        let mut rgb = [0.0f32; 3];
        for (l, &w) in weights.iter().enumerate() {
            let base = l * stride_lut;
            rgb[0] += w * basis[base + idx];
            rgb[1] += w * basis[base + cube + idx];
            rgb[2] += w * basis[base + 2 * cube + idx];
        }
        data.push([
            rgb[0].clamp(0.0, 1.0),
            rgb[1].clamp(0.0, 1.0),
            rgb[2].clamp(0.0, 1.0),
        ]);
    }
    RgbTable3d {
        size: n as u16,
        data,
    }
}

#[inline]
fn srgb_encode(v: f32) -> f32 {
    let x = v.clamp(0.0, 1.0);
    if x <= 0.003_130_8 {
        12.92 * x
    } else {
        1.055 * x.powf(1.0 / 2.4) - 0.055
    }
}

#[inline]
fn srgb_decode(v: f32) -> f32 {
    let x = v.clamp(0.0, 1.0);
    if x <= 0.040_45 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

/// Narkowicz ACES display tone fit used by greycard's default finish curve.
#[inline]
fn aces_tone(x: f32) -> f32 {
    let x = x.max(0.0);
    ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0)
}

/// Exact closed-form inverse of [`aces_tone`] on `[0.0, 0.995]`.
#[inline]
fn inv_aces_tone(y: f32) -> f32 {
    let y = y.clamp(0.0, 0.995);
    if y <= 0.0 {
        return 0.0;
    }
    let a = 2.51 - 2.43 * y;
    let b = 0.03 - 0.59 * y;
    let c = 0.14 * y;
    let disc = (b * b + 4.0 * a * c).max(0.0).sqrt();
    ((-b + disc) / (2.0 * a)).max(0.0)
}

#[inline]
fn mat3_mul(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn working_srgb_matrices() -> ([[f32; 3]; 3], [[f32; 3]; 3]) {
    let to_srgb = WORKING_SPACE
        .to_space_matrix(&RgbSpace::SRGB, CAT)
        .expect("Rec.2020 -> sRGB")
        .rows
        .map(|r| r.map(|v| v as f32));
    let from_srgb = RgbSpace::SRGB
        .to_space_matrix(&WORKING_SPACE, CAT)
        .expect("sRGB -> Rec.2020")
        .rows
        .map(|r| r.map(|v| v as f32));
    (to_srgb, from_srgb)
}

/// Area-average `scene` (linear Rec.2020) onto `256 × 256` planar NCHW sRGB
/// `[0, 1]` through greycard's baseline + ACES tone curve so the FiveK
/// classifier sees the exact SDR appearance shown when Adaptive Color is off.
pub fn prepare_fivek_input(scene: &WorkingImage, baseline: f32) -> Vec<f32> {
    let side = FIVEK_INPUT_SIDE;
    let plane = side * side;
    let mut out = vec![0.0f32; 3 * plane];
    if scene.width == 0 || scene.height == 0 || scene.data.is_empty() {
        return out;
    }
    let gain = baseline.exp2();
    let (to_srgb, _) = working_srgb_matrices();
    for ty in 0..side {
        let y0 = (ty * scene.height) / side;
        let y1 = (((ty + 1) * scene.height) / side)
            .max(y0 + 1)
            .min(scene.height);
        for tx in 0..side {
            let x0 = (tx * scene.width) / side;
            let x1 = (((tx + 1) * scene.width) / side)
                .max(x0 + 1)
                .min(scene.width);
            let mut sum = [0.0f64; 3];
            let mut count = 0u64;
            let sy_step = ((y1 - y0) / 4).max(1);
            let sx_step = ((x1 - x0) / 4).max(1);
            let mut sy = y0;
            while sy < y1 {
                let mut sx = x0;
                while sx < x1 {
                    let px = scene.pixel(sx, sy);
                    for k in 0..3 {
                        if px[k].is_finite() && px[k] > 0.0 {
                            sum[k] += f64::from(px[k]);
                        }
                    }
                    count += 1;
                    sx += sx_step;
                }
                sy += sy_step;
            }
            let inv = 1.0 / (count.max(1) as f64);
            let exposed = [
                (sum[0] * inv) as f32 * gain,
                (sum[1] * inv) as f32 * gain,
                (sum[2] * inv) as f32 * gain,
            ];
            let toned = exposed.map(aces_tone);
            let lin_srgb = mat3_mul(&to_srgb, toned);
            let idx = ty * side + tx;
            out[idx] = srgb_encode(lin_srgb[0]);
            out[plane + idx] = srgb_encode(lin_srgb[1]);
            out[2 * plane + idx] = srgb_encode(lin_srgb[2]);
        }
    }
    out
}

/// Lift a FiveK `33 × 33 × 33` display-referred sRGB 3D LUT into a
/// scene-referred linear Rec.2020 shaper-space `RgbTable3d` so downstream
/// `baseline -> aces_tone -> Rec.2020->sRGB` reproduces the FiveK Expert C
/// output cleanly while preserving wide-gamut colors and HDR headroom > +5 EV.
pub fn lift_srgb_lut_to_working_rgbt(srgb_lut: &RgbTable3d, baseline: f32) -> RgbTable3d {
    let n = usize::from(DEFAULT_RGBT_SIZE);
    let denom = (n - 1) as f32;
    let gain = baseline.exp2().max(1e-4);
    let inv_gain = 1.0 / gain;
    let (to_srgb, from_srgb) = working_srgb_matrices();
    let mut data = Vec::with_capacity(n * n * n);

    for bi in 0..n {
        let sb = bi as f32 / denom;
        let lb = shaper_decode(sb);
        for gi in 0..n {
            let sg = gi as f32 / denom;
            let lg = shaper_decode(sg);
            for ri in 0..n {
                let sr = ri as f32 / denom;
                let lr = shaper_decode(sr);

                if ri == 0 && gi == 0 && bi == 0 {
                    data.push([0.0, 0.0, 0.0]);
                    continue;
                }

                let exposed = [lr * gain, lg * gain, lb * gain];
                let toned_2020 = exposed.map(aces_tone);
                let peak = toned_2020[0].max(toned_2020[1]).max(toned_2020[2]);

                // Project to sRGB for FiveK lookup, keeping any wide-gamut
                // Rec.2020 residual so out-of-sRGB colors don't hard-clip.
                let lin_srgb_raw = mat3_mul(&to_srgb, toned_2020);
                let lin_srgb_clamped = lin_srgb_raw.map(|v| v.clamp(0.0, 1.0));
                let in_gamut_2020 = mat3_mul(&from_srgb, lin_srgb_clamped);
                let oog_residual = [
                    toned_2020[0] - in_gamut_2020[0],
                    toned_2020[1] - in_gamut_2020[1],
                    toned_2020[2] - in_gamut_2020[2],
                ];

                let srgb_in = lin_srgb_clamped.map(srgb_encode);
                let srgb_out = srgb_lut.sample(srgb_in).map(|v| v.clamp(0.0, 1.0));
                let lin_srgb_out = srgb_out.map(srgb_decode);
                let mut out_toned_2020 = mat3_mul(&from_srgb, lin_srgb_out);
                for k in 0..3 {
                    out_toned_2020[k] = (out_toned_2020[k] + oog_residual[k]).clamp(0.0, 0.992);
                }

                // Anchor near-black smoothly so FiveK never lifts pure blacks
                // into flat milky grey.
                let dark_anchor = smoothstep(0.002, 0.035, peak);
                let out_lin2020 = [0, 1, 2].map(|k| {
                    let back = inv_aces_tone(out_toned_2020[k]) * inv_gain;
                    let orig = [lr, lg, lb][k];
                    let anchored = orig + (back - orig) * dark_anchor;
                    anchored.max(0.0)
                });

                // Above display shoulder (peak > 0.88), fade back smoothly to
                // identity in shaper space so HDR peaks (+3..+5 EV) stay unclipped.
                let hdr_fade = 1.0 - smoothstep(0.88, 0.985, peak);
                let s_orig = [sr, sg, sb];
                let s_lifted = [
                    shaper_encode(out_lin2020[0]).clamp(0.0, 1.0),
                    shaper_encode(out_lin2020[1]).clamp(0.0, 1.0),
                    shaper_encode(out_lin2020[2]).clamp(0.0, 1.0),
                ];
                data.push([
                    s_orig[0] + (s_lifted[0] - s_orig[0]) * hdr_fade,
                    s_orig[1] + (s_lifted[1] - s_orig[1]) * hdr_fade,
                    s_orig[2] + (s_lifted[2] - s_orig[2]) * hdr_fade,
                ]);
            }
        }
    }

    RgbTable3d {
        size: DEFAULT_RGBT_SIZE,
        data,
    }
}

/// Scene white in stops over mid grey (`0.18`), matching `auto.rs` and
/// `finish.rs`.
const SCENE_WHITE_STOPS: f32 = 2.47;

/// Semantic probability masks used by the Stage 1 generator.
/// When ONNX models are not downloaded yet, callers may pass
/// `SemanticMaps::default()` to build the Global `128×96×33` PGTM +
/// `33³` Global RGBT immediately.
#[derive(Debug, Clone, Default)]
pub struct SemanticMaps {
    pub subject: Option<Mask>,
    pub sky: Option<Mask>,
    pub person: Option<Mask>,
    pub face: Option<Mask>,
}

/// The three models used by Stage 1 semantic analysis (`Subject`, `Sky`,
/// `People`).
pub fn required_models(
    store: Option<&Store>,
    providers: &[Provider],
    unavailable: &[&str],
) -> [&'static Model; 3] {
    [
        subject::model_for(store, providers, unavailable),
        &SKY,
        &SAM3,
    ]
}

/// Which of the Stage 1 semantic models are not yet in `store`.
pub fn missing_models(
    store: &Store,
    providers: &[Provider],
    unavailable: &[&str],
) -> Vec<&'static Model> {
    required_models(Some(store), providers, unavailable)
        .into_iter()
        .filter(|m| !store.have(m))
        .collect()
}

/// Run `Subject` on `preview` to produce the subject probability mask.
pub fn subject_mask(preview: &Rgb8, subject: &mut Subject) -> std::result::Result<Mask, String> {
    subject
        .mask(preview)
        .map_err(|e| format!("adaptive subject mask: {e}"))
}

/// Run `Sky` (with its sky gate) on `preview` to produce the sky
/// probability mask, or `None` when the gate detects no sky.
pub fn sky_mask(preview: &Rgb8, sky: &mut Sky) -> std::result::Result<Option<Mask>, String> {
    let prior = sky
        .prior(preview)
        .map_err(|e| format!("adaptive sky prior: {e}"))?;
    Ok(if sky::gate(&prior).is_ok() {
        Some(prior.labeled_sky())
    } else {
        None
    })
}

/// Run `SAM3` (`"person"` and `"face"`) on `preview` to produce the
/// person and face probability masks.
pub fn people_masks(
    preview: &Rgb8,
    sam3: &mut Sam3,
    presets: &Presets,
) -> std::result::Result<(Option<Mask>, Option<Mask>), String> {
    let enc = sam3
        .encode(preview)
        .map_err(|e| format!("adaptive people encode: {e}"))?;
    let person_phrase = presets
        .get(sam3::PERSON)
        .map_err(|e| format!("adaptive person phrase: {e}"))?;
    let person_found = sam3
        .decode(&enc, person_phrase)
        .map_err(|e| format!("adaptive person decode: {e}"))?;
    let person = if person_found.over(sam3::CUT).next().is_some() {
        Some(sam3::union(&person_found.instances, sam3::CUT))
    } else {
        None
    };

    let face_phrase = presets
        .get(sam3::FACE)
        .map_err(|e| format!("adaptive face phrase: {e}"))?;
    let face_found = sam3
        .decode(&enc, face_phrase)
        .map_err(|e| format!("adaptive face decode: {e}"))?;
    let face = if face_found.over(sam3::CUT).next().is_some() {
        Some(sam3::union(&face_found.instances, sam3::CUT))
    } else {
        None
    };

    Ok((person, face))
}

/// Run `Subject`, `Sky` (gated), and `SAM3` (`"person"` and `"face"`)
/// on `preview` to produce the semantic probability maps.
pub fn analyze_masks(
    preview: &Rgb8,
    subject: &mut Subject,
    sky: &mut Sky,
    sam3: &mut Sam3,
    presets: &Presets,
) -> std::result::Result<SemanticMaps, String> {
    let subject = Some(subject_mask(preview, subject)?);
    let sky = sky_mask(preview, sky)?;
    let (person, face) = people_masks(preview, sam3, presets)?;
    Ok(SemanticMaps {
        subject,
        sky,
        person,
        face,
    })
}

/// Sample a probability mask at normalized `(u, v)` using bilinear
/// interpolation; returns `0.0` when `mask` is `None`.
#[inline]
fn sample_mask(mask: Option<&Mask>, u: f32, v: f32) -> f32 {
    let Some(m) = mask else {
        return 0.0;
    };
    if m.width == 0 || m.height == 0 || m.data.len() < m.width * m.height {
        return 0.0;
    }
    let gx = u.clamp(0.0, 1.0) * (m.width.saturating_sub(1) as f32);
    let gy = v.clamp(0.0, 1.0) * (m.height.saturating_sub(1) as f32);
    let x0 = (gx.floor() as usize).min(m.width - 1);
    let y0 = (gy.floor() as usize).min(m.height - 1);
    let x1 = (x0 + 1).min(m.width - 1);
    let y1 = (y0 + 1).min(m.height - 1);
    let fx = gx - x0 as f32;
    let fy = gy - y0 as f32;
    let a = m.data[y0 * m.width + x0];
    let b = m.data[y0 * m.width + x1];
    let c = m.data[y1 * m.width + x0];
    let d = m.data[y1 * m.width + x1];
    let top = a + (b - a) * fx;
    let bot = c + (d - c) * fx;
    (top + (bot - top) * fy).clamp(0.0, 1.0)
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn quantile_sorted(sorted: &[f32], q: f32) -> f32 {
    if sorted.is_empty() {
        return 0.0;
    }
    let pos = q.clamp(0.0, 1.0) * (sorted.len() - 1) as f32;
    let lo = pos.floor() as usize;
    let hi = (lo + 1).min(sorted.len() - 1);
    let t = pos - lo as f32;
    sorted[lo] + (sorted[hi] - sorted[lo]) * t
}

/// Fast separable box mean filter with clamped border, radius `r`.
fn box_mean(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    if r == 0 || w == 0 || h == 0 {
        return src.to_vec();
    }
    let mut tmp = vec![0.0f32; w * h];
    let diam = (2 * r + 1) as f32;
    for y in 0..h {
        let row = &src[y * w..(y + 1) * w];
        let mut sum = 0.0f32;
        for dx in -(r as isize)..=(r as isize) {
            let x = dx.clamp(0, w as isize - 1) as usize;
            sum += row[x];
        }
        tmp[y * w] = sum / diam;
        for x in 1..w {
            let old = (x as isize - 1 - r as isize).clamp(0, w as isize - 1) as usize;
            let add = (x as isize + r as isize).clamp(0, w as isize - 1) as usize;
            sum += row[add] - row[old];
            tmp[y * w + x] = sum / diam;
        }
    }
    let mut out = vec![0.0f32; w * h];
    for x in 0..w {
        let mut sum = 0.0f32;
        for dy in -(r as isize)..=(r as isize) {
            let y = dy.clamp(0, h as isize - 1) as usize;
            sum += tmp[y * w + x];
        }
        out[x] = sum / diam;
        for y in 1..h {
            let old = (y as isize - 1 - r as isize).clamp(0, h as isize - 1) as usize;
            let add = (y as isize + r as isize).clamp(0, h as isize - 1) as usize;
            sum += tmp[add * w + x] - tmp[old * w + x];
            out[y * w + x] = sum / diam;
        }
    }
    out
}

/// Self-guided edge-preserving filter (He et al. 2013) on a 2D field:
/// smooths flat/textured regions while respecting strong luminance edges
/// so local tone curves never produce halos across sharp boundaries.
fn guided_self(src: &[f32], w: usize, h: usize, radius: usize, eps: f32) -> Vec<f32> {
    let mean_i = box_mean(src, w, h, radius);
    let sq: Vec<f32> = src.iter().map(|&v| v * v).collect();
    let mean_ii = box_mean(&sq, w, h, radius);
    let mut a = vec![0.0f32; w * h];
    let mut b = vec![0.0f32; w * h];
    for k in 0..(w * h) {
        let var = (mean_ii[k] - mean_i[k] * mean_i[k]).max(0.0);
        let ak = var / (var + eps);
        a[k] = ak;
        b[k] = mean_i[k] * (1.0 - ak);
    }
    let mean_a = box_mean(&a, w, h, radius);
    let mean_b = box_mean(&b, w, h, radius);
    (0..(w * h))
        .map(|k| mean_a[k] * src[k] + mean_b[k])
        .collect()
}

/// Linear Rec.2020 -> Oklab `(L, a, b)` via `greycard_core::color::Oklab`
/// (verified exact inverse in `greycard-core/src/color.rs`).
#[inline]
fn rec2020_to_oklab(ok: &greycard_core::color::Oklab, rgb: [f32; 3]) -> [f32; 3] {
    ok.of([rgb[0].max(0.0), rgb[1].max(0.0), rgb[2].max(0.0)])
}

/// Oklab `(L, a, b)` -> linear Rec.2020 (clamped non-negative).
#[inline]
fn oklab_to_rec2020(ok: &greycard_core::color::Oklab, lab: [f32; 3]) -> [f32; 3] {
    ok.to_rgb(lab).map(|v| v.max(0.0))
}

/// Circular Gaussian bump around `center_deg` with half-width `sigma_deg`.
#[inline]
fn hue_bump(hue_deg: f32, center_deg: f32, sigma_deg: f32) -> f32 {
    let mut d = (hue_deg - center_deg) % 360.0;
    if d > 180.0 {
        d -= 360.0;
    } else if d < -180.0 {
        d += 360.0;
    }
    let t = d / sigma_deg;
    (-0.5 * t * t).exp()
}

/// Build a `33³` 3D RGBT in shifted-log shaper space by shaping every
/// node in Oklab `(L, C, h)` for clean, artifact-free per-hue color grading.
#[derive(Clone, Copy)]
enum RgbtRole {
    Global { base_vibrance: f32, has_face: bool },
    Sky { base_vibrance: f32 },
    Subject { base_vibrance: f32, has_face: bool },
}

fn build_rgbt(size: u16, role: RgbtRole) -> RgbTable3d {
    let ok = greycard_core::color::Oklab::for_working_space();
    let n = usize::from(size);
    let denom = (n - 1) as f32;
    let mut data = Vec::with_capacity(n * n * n);

    for bi in 0..n {
        let sb = bi as f32 / denom;
        let lb = shaper_decode(sb);
        for gi in 0..n {
            let sg = gi as f32 / denom;
            let lg = shaper_decode(sg);
            for ri in 0..n {
                let sr = ri as f32 / denom;
                let lr = shaper_decode(sr);

                if ri == 0 && gi == 0 && bi == 0 {
                    data.push([0.0, 0.0, 0.0]);
                    continue;
                }

                let [mut l, mut a, mut b] = rec2020_to_oklab(&ok, [lr, lg, lb]);
                let c = (a * a + b * b).sqrt();
                // Smooth chroma-presence gate so pure neutrals stay neutral.
                let c_gate = smoothstep(0.004, 0.032, c);
                let mut hue_deg = b.atan2(a).to_degrees().rem_euclid(360.0);

                // Relative chroma normalized to lightness (prevents clipping
                // dark or bright already-saturated colors).
                let c_rel = (c / (l.max(0.08) * 0.42)).clamp(0.0, 1.5);
                let vibrance_guard = 1.0 - smoothstep(0.45, 1.15, c_rel) * 0.65;
                // Keep near-black and extreme highlights gently protected.
                let l_guard = smoothstep(0.05, 0.20, l) * (1.0 - smoothstep(0.92, 1.40, l) * 0.55);

                // Per-hue masks in Oklab degrees:
                // ~35..65°: red-orange / skin tones
                // ~115..165°: foliage yellow-green / green
                // ~220..275°: cyan-blue / alpine sky blue
                let w_skin = hue_bump(hue_deg, 46.0, 16.0);
                let w_red_warm = hue_bump(hue_deg, 28.0, 22.0);
                let w_foliage = hue_bump(hue_deg, 138.0, 24.0);
                let w_blue = hue_bump(hue_deg, 250.0, 28.0);
                let w_cyan = hue_bump(hue_deg, 205.0, 22.0);
                let w_sunset = hue_bump(hue_deg, 55.0, 28.0);

                let (mut chroma_scale, mut l_delta, mut hue_shift) = (1.0f32, 0.0f32, 0.0f32);

                match role {
                    RgbtRole::Global {
                        base_vibrance,
                        has_face,
                    } => {
                        let skin_damp = if has_face {
                            1.0 - w_skin * 0.68
                        } else {
                            1.0 - w_skin * 0.40
                        };
                        chroma_scale += base_vibrance * vibrance_guard * l_guard * skin_damp;
                        // Subtle alpine sky/water clarity and natural foliage alignment
                        // (restraint matching Lightroom's Adaptive Color).
                        chroma_scale += (0.07 * w_blue + 0.03 * w_cyan) * vibrance_guard * l_guard;
                        l_delta -= 0.014 * w_blue * c_gate * smoothstep(0.30, 0.75, l);
                        hue_shift += 2.5 * w_cyan * c_gate;
                        chroma_scale += 0.04 * w_foliage * vibrance_guard * l_guard;
                        hue_shift += 2.0 * w_foliage * c_gate;
                        l_delta -= 0.006 * w_foliage * c_gate * smoothstep(0.28, 0.68, l);
                        chroma_scale += 0.02 * w_red_warm * vibrance_guard * l_guard * skin_damp;
                    }
                    RgbtRole::Sky { base_vibrance } => {
                        // Dedicated Sky RGBT: deeper azure blues, clean neutral
                        // clouds, and lush golden-hour sunset tones.
                        chroma_scale += (base_vibrance * 0.90
                            + 0.32 * w_blue
                            + 0.16 * w_cyan
                            + 0.24 * w_sunset)
                            * vibrance_guard
                            * l_guard;
                        // Deepen sky blues noticeably while leaving white clouds crisp.
                        l_delta -=
                            (0.042 * w_blue + 0.018 * w_cyan) * c_gate * smoothstep(0.25, 0.75, l);
                        // Nudge greenish cyan sky cleanly toward deep blue.
                        hue_shift += 6.5 * w_cyan * c_gate;
                        // Subtle warm richness on sunset clouds.
                        l_delta -= 0.012 * w_sunset * c_gate * smoothstep(0.45, 0.85, l);
                    }
                    RgbtRole::Subject {
                        base_vibrance,
                        has_face,
                    } => {
                        // Dedicated Subject RGBT: protects skin tones strictly
                        // when faces are present while giving non-skin clothing/
                        // subject colors crisp separation.
                        let skin_damp = if has_face {
                            1.0 - w_skin * 0.78
                        } else {
                            1.0 - w_skin * 0.40
                        };
                        chroma_scale += (base_vibrance * 1.05 + 0.08 * w_red_warm + 0.08 * w_blue)
                            * vibrance_guard
                            * l_guard
                            * skin_damp;
                        // Healthy luminous skin lift on moderate chroma skin tones.
                        if has_face {
                            let skin_mid = w_skin * c_gate * (1.0 - smoothstep(0.55, 1.0, c_rel));
                            l_delta += 0.012 * skin_mid * smoothstep(0.25, 0.70, l);
                            hue_shift += 1.5 * skin_mid;
                        }
                    }
                }

                // Apply Oklab adjustments cleanly.
                hue_deg = (hue_deg + hue_shift).rem_euclid(360.0);
                let c_out = (c * chroma_scale.clamp(0.75, 1.65)).max(0.0);
                let (sin_h, cos_h) = hue_deg.to_radians().sin_cos();
                a = c_out * cos_h;
                b = c_out * sin_h;
                l = (l + l_delta).max(0.0);

                let out_rgb = oklab_to_rec2020(&ok, [l, a, b]);
                data.push([
                    shaper_encode(out_rgb[0]).clamp(0.0, 1.0),
                    shaper_encode(out_rgb[1]).clamp(0.0, 1.0),
                    shaper_encode(out_rgb[2]).clamp(0.0, 1.0),
                ]);
            }
        }
    }

    RgbTable3d { size, data }
}

/// Resample the per-pixel union (`max`) of up to two optional `Mask`s
/// (even with differing dimensions, e.g. Subject 1024×1024 + SAM3 288×288)
/// onto a `mw × mh` `CompactMask` (`u8`) with a light 3×3 feather.
fn resample_compact_mask_union(
    a: Option<&Mask>,
    b: Option<&Mask>,
    mw: u16,
    mh: u16,
) -> CompactMask {
    let w = usize::from(mw);
    let h = usize::from(mh);
    let mut raw = vec![0.0f32; w * h];
    for y in 0..h {
        let v = (y as f32 + 0.5) / h as f32;
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32;
            let va = sample_mask(a, u, v);
            let vb = sample_mask(b, u, v);
            raw[y * w + x] = va.max(vb);
        }
    }
    let smooth = box_mean(&raw, w, h, 1);
    let data = smooth
        .into_iter()
        .map(|p| (p.clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect();
    CompactMask {
        width: mw,
        height: mh,
        data,
    }
}

/// Resample a single `Mask` to `mw × mh` `CompactMask` (`u8`) with
/// a light 3×3 feather for silky-smooth RGBT transitions.
fn resample_compact_mask(mask: &Mask, mw: u16, mh: u16) -> CompactMask {
    resample_compact_mask_union(Some(mask), None, mw, mh)
}

/// Build an Adobe-style [`AdaptiveMap`] combining the neural MIT-Adobe FiveK
/// `33³` 3D LUT (for global tone & natural photographer-trained color) with a
/// gentle local-only `128 × 96 × 33` self-guided edge-aware PGTM (for halo-free
/// shadow/highlight dynamic-range recovery with anchored deep blacks).
pub fn build_adaptive_map_with_fivek(
    scene: &WorkingImage,
    baseline: f32,
    fivek_srgb_lut: &RgbTable3d,
) -> AdaptiveMap {
    let landscape = scene.width >= scene.height;
    if scene.width == 0 || scene.height == 0 || scene.data.is_empty() {
        return AdaptiveMap::identity(landscape);
    }

    let (gw_u16, gh_u16) = if landscape {
        (DEFAULT_PGTM_LONG, DEFAULT_PGTM_SHORT)
    } else {
        (DEFAULT_PGTM_SHORT, DEFAULT_PGTM_LONG)
    };
    let gw = usize::from(gw_u16);
    let gh = usize::from(gh_u16);
    let gn = usize::from(DEFAULT_PGTM_ENTRIES);

    let gain_base = baseline.exp2();
    let mut cell_stops = vec![0.0f32; gw * gh];
    let mut valid_stops = Vec::with_capacity(gw * gh);

    for gy in 0..gh {
        let y0 = (gy * scene.height) / gh;
        let y1 = (((gy + 1) * scene.height) / gh)
            .max(y0 + 1)
            .min(scene.height);
        for gx in 0..gw {
            let x0 = (gx * scene.width) / gw;
            let x1 = (((gx + 1) * scene.width) / gw).max(x0 + 1).min(scene.width);
            let mut sum_y = 0.0f64;
            let mut count = 0u64;
            let sy_step = ((y1 - y0) / 4).max(1);
            let sx_step = ((x1 - x0) / 4).max(1);
            let mut sy = y0;
            while sy < y1 {
                let mut sx = x0;
                while sx < x1 {
                    let px = scene.pixel(sx, sy);
                    let r = if px[0].is_finite() {
                        px[0].max(0.0)
                    } else {
                        0.0
                    };
                    let g = if px[1].is_finite() {
                        px[1].max(0.0)
                    } else {
                        0.0
                    };
                    let b = if px[2].is_finite() {
                        px[2].max(0.0)
                    } else {
                        0.0
                    };
                    let y = (LUMA[0] * r + LUMA[1] * g + LUMA[2] * b) * gain_base;
                    sum_y += f64::from(y);
                    count += 1;
                    sx += sx_step;
                }
                sy += sy_step;
            }
            let mean_y = (sum_y / (count.max(1) as f64)) as f32;
            let stops = (mean_y.max(1e-6) / MID_GREY).log2();
            cell_stops[gy * gw + gx] = stops;
            if mean_y > 1e-5 {
                valid_stops.push(stops);
            }
        }
    }
    if valid_stops.is_empty() {
        return AdaptiveMap::identity(landscape);
    }
    valid_stops.sort_by(|a, b| a.total_cmp(b));
    let p10 = quantile_sorted(&valid_stops, 0.10);
    let p50 = quantile_sorted(&valid_stops, 0.50);
    let p97 = quantile_sorted(&valid_stops, 0.97);
    let p99 = quantile_sorted(&valid_stops, 0.99);
    let dr_stops = (p97 - p10).max(0.5);
    let is_night = p99 >= SCENE_WHITE_STOPS - 1.1 && p50 < -2.8;

    // Multi-scale self-guided edge-aware luminance envelope on 128×96.
    // Purely local deviation around scene median `p50` — FiveK owns global
    // exposure & global color, while PGTM recovers high-DR shadow/highlight
    // detail along sharp edges with zero halos and anchored deep blacks.
    let env_fine = guided_self(&cell_stops, gw, gh, 6, 0.55);
    let env_broad = guided_self(&cell_stops, gw, gh, 16, 1.25);

    // Scale local HDR assistance with actual scene dynamic range:
    // flat scenes stay nearly untouched; high-DR backlit/landscape scenes
    // get clean shadow recovery + highlight rolloff.
    let hdr_factor = smoothstep(3.5, 8.0, dr_stops);
    let local_strength = if is_night {
        0.08
    } else {
        0.10 + 0.20 * hdr_factor
    };
    let shadow_lift = if is_night {
        0.12
    } else {
        ((-1.8 - p10).max(0.0) * 0.22 * hdr_factor).clamp(0.0, 0.55)
    };
    let highlight_pull =
        ((p97 - (SCENE_WHITE_STOPS - 1.2)).max(0.0) * 0.30 * hdr_factor).clamp(0.0, 0.65);

    let z_stops_in: Vec<f32> = (0..gn)
        .map(|z| {
            let s = z as f32 / (gn - 1) as f32;
            let y = shaper_decode(s).max(1e-6);
            (y / MID_GREY).log2() + baseline
        })
        .collect();

    let mut pgtm = GainGrid::identity(gw_u16, gh_u16, DEFAULT_PGTM_ENTRIES);
    for gy in 0..gh {
        for gx in 0..gw {
            let cell = gy * gw + gx;
            let env = 0.55 * env_fine[cell] + 0.45 * env_broad[cell];
            let spatial_ev = (-(env - p50) * local_strength).clamp(-0.42, 0.45);

            let base_idx = cell * gn;
            let mut prev_out = f32::NEG_INFINITY;
            for (z, &st_in) in z_stops_in.iter().enumerate() {
                // Anchor deep blacks (< -4.4 stops) so black jackets/shadows
                // stay rich black instead of lifting to flat grey.
                let black_anchor = smoothstep(-4.6, -2.5, st_in);
                let sh_mask = black_anchor * (1.0 - smoothstep(-1.4, 0.25, st_in));
                let hi_mask = smoothstep(0.20, 2.2, st_in);
                let local_ev = if spatial_ev > 0.0 {
                    spatial_ev * black_anchor
                } else {
                    spatial_ev * smoothstep(-2.5, 0.0, st_in)
                };

                let mut log_gain =
                    (local_ev + shadow_lift * sh_mask - highlight_pull * hi_mask).clamp(-1.4, 1.4);

                let mut out_st = st_in + log_gain;
                if z > 0 {
                    let min_step = 0.20 * (st_in - z_stops_in[z - 1]).max(0.0);
                    let floor_out = prev_out + min_step;
                    if out_st < floor_out {
                        out_st = floor_out;
                        log_gain = (out_st - st_in).clamp(-1.4, 1.4);
                    }
                }
                prev_out = out_st;
                pgtm.log_gains[base_idx + z] = log_gain;
            }
        }
    }

    let global_rgbt = lift_srgb_lut_to_working_rgbt(fivek_srgb_lut, baseline);
    let mut map = AdaptiveMap {
        pgtm,
        global_rgbt,
        sky_rgbt: None,
        subject_rgbt: None,
        sky_mask: None,
        subject_mask: None,
    };
    map.quantize_f16();
    map
}

/// Build an Adobe-style [`AdaptiveMap`] (`128×96×33` edge-aware PGTM +
/// `33³` Global / optional Sky / optional Subject RGBTs + `256×192` `u8`
/// masks) from the uncropped developed linear Rec.2020 `scene`, its body
/// `baseline` (in stops), and semantic masks `maps`.
///
/// Used as the restrained offline fallback when the FiveK ONNX model is not
/// downloaded yet (and with optional semantic masks).
pub fn build_adaptive_map(scene: &WorkingImage, baseline: f32, maps: &SemanticMaps) -> AdaptiveMap {
    let landscape = scene.width >= scene.height;
    if scene.width == 0 || scene.height == 0 || scene.data.is_empty() {
        return AdaptiveMap::identity(landscape);
    }

    let (gw_u16, gh_u16) = if landscape {
        (DEFAULT_PGTM_LONG, DEFAULT_PGTM_SHORT)
    } else {
        (DEFAULT_PGTM_SHORT, DEFAULT_PGTM_LONG)
    };
    let (mw_u16, mh_u16) = if landscape {
        (DEFAULT_MASK_LONG, DEFAULT_MASK_SHORT)
    } else {
        (DEFAULT_MASK_SHORT, DEFAULT_MASK_LONG)
    };
    let gw = usize::from(gw_u16);
    let gh = usize::from(gh_u16);
    let gn = usize::from(DEFAULT_PGTM_ENTRIES);

    // 1. Area-average the developed scene directly onto the 128x96 PGTM grid.
    let mut cell_stops = vec![0.0f32; gw * gh];
    let mut cell_sky = vec![0.0f32; gw * gh];
    let mut cell_subj = vec![0.0f32; gw * gh];
    let mut cell_face = vec![0.0f32; gw * gh];
    let mut lumas_eff = Vec::with_capacity(gw * gh);

    let mut subj_sum = 0.0f64;
    let mut subj_w = 0.0f64;
    let mut face_sum = 0.0f64;
    let mut face_w = 0.0f64;
    let mut sky_sum = 0.0f64;
    let mut sky_w = 0.0f64;
    let mut bg_sum = 0.0f64;
    let mut bg_w = 0.0f64;
    let mut chroma_sum = 0.0f64;
    let mut chroma_count = 0usize;

    for gy in 0..gh {
        let y0 = gy * scene.height / gh;
        let y1 = ((gy + 1) * scene.height / gh).max(y0 + 1).min(scene.height);
        let sy_step = ((y1 - y0) / 3).max(1);
        let v = (gy as f32 + 0.5) / gh as f32;
        for gx in 0..gw {
            let x0 = gx * scene.width / gw;
            let x1 = ((gx + 1) * scene.width / gw).max(x0 + 1).min(scene.width);
            let sx_step = ((x1 - x0) / 3).max(1);
            let u = (gx as f32 + 0.5) / gw as f32;

            let mut acc_rgb = [0.0f64; 3];
            let mut n_px = 0u32;
            let mut py = y0;
            while py < y1 {
                let mut px = x0;
                while px < x1 {
                    let raw = scene.pixel(px, py);
                    for k in 0..3 {
                        let c = if raw[k].is_finite() {
                            raw[k].max(0.0)
                        } else {
                            0.0
                        };
                        acc_rgb[k] += f64::from(c);
                    }
                    n_px += 1;
                    px += sx_step;
                }
                py += sy_step;
            }
            let inv = 1.0 / f64::from(n_px.max(1));
            let rgb = [
                (acc_rgb[0] * inv) as f32,
                (acc_rgb[1] * inv) as f32,
                (acc_rgb[2] * inv) as f32,
            ];
            let y = (LUMA[0] * rgb[0] + LUMA[1] * rgb[1] + LUMA[2] * rgb[2]).max(1e-6);
            let stops_eff = ((y / MID_GREY).log2() + baseline).clamp(-7.5, 5.5);

            let cmax = rgb[0].max(rgb[1]).max(rgb[2]);
            let cmin = rgb[0].min(rgb[1]).min(rgb[2]);
            let chroma = if cmax > 1e-5 {
                ((cmax - cmin) / cmax).clamp(0.0, 1.0)
            } else {
                0.0
            };

            let w_subj = sample_mask(maps.subject.as_ref(), u, v);
            let w_sky = sample_mask(maps.sky.as_ref(), u, v);
            let w_person = sample_mask(maps.person.as_ref(), u, v);
            let w_face = sample_mask(maps.face.as_ref(), u, v);
            let w_body = w_subj.max(w_person);
            let w_bg = (1.0 - w_body).clamp(0.0, 1.0) * (1.0 - w_sky).clamp(0.0, 1.0);

            let idx = gy * gw + gx;
            cell_stops[idx] = stops_eff;
            cell_sky[idx] = w_sky;
            cell_subj[idx] = w_body;
            cell_face[idx] = w_face;
            lumas_eff.push(stops_eff);

            if y > 0.01 {
                chroma_sum += f64::from(chroma);
                chroma_count += 1;
            }
            if w_body > 0.1 {
                subj_sum += f64::from(stops_eff) * f64::from(w_body);
                subj_w += f64::from(w_body);
            }
            if w_face > 0.1 {
                face_sum += f64::from(stops_eff) * f64::from(w_face);
                face_w += f64::from(w_face);
            }
            if w_sky > 0.1 {
                sky_sum += f64::from(stops_eff) * f64::from(w_sky);
                sky_w += f64::from(w_sky);
            }
            if w_bg > 0.1 {
                bg_sum += f64::from(stops_eff) * f64::from(w_bg);
                bg_w += f64::from(w_bg);
            }
        }
    }

    // 2. Scene-level tonal & semantic statistics.
    lumas_eff.sort_by(|a, b| a.total_cmp(b));
    let n_total = (gw * gh) as f64;
    let p05 = quantile_sorted(&lumas_eff, 0.05);
    let p10 = quantile_sorted(&lumas_eff, 0.10);
    let p25 = quantile_sorted(&lumas_eff, 0.25);
    let p50 = quantile_sorted(&lumas_eff, 0.50);
    let p90 = quantile_sorted(&lumas_eff, 0.90);
    let p97 = quantile_sorted(&lumas_eff, 0.97);
    let p99 = quantile_sorted(&lumas_eff, 0.99);

    let trim_lo = lumas_eff.len() / 10;
    let trim_hi = (lumas_eff.len() * 9 / 10)
        .max(trim_lo + 1)
        .min(lumas_eff.len());
    let middle = (lumas_eff[trim_lo..trim_hi]
        .iter()
        .map(|&v| f64::from(v))
        .sum::<f64>()
        / (trim_hi - trim_lo).max(1) as f64) as f32;
    let dr_stops = (p97 - p05).clamp(0.5, 14.0);
    let mean_chroma = if chroma_count > 0 {
        (chroma_sum / chroma_count as f64) as f32
    } else {
        0.25
    };

    let has_subj = subj_w / n_total >= 0.005;
    let has_face = face_w / n_total >= 0.002;
    let has_sky = sky_w / n_total >= 0.005;
    let has_bg = bg_w / n_total >= 0.05;

    let subj_mean = if has_subj {
        (subj_sum / subj_w) as f32
    } else {
        p50
    };
    let face_mean = if has_face {
        (face_sum / face_w) as f32
    } else {
        subj_mean
    };
    let sky_mean = if has_sky {
        (sky_sum / sky_w) as f32
    } else {
        p90
    };
    let bg_mean = if has_bg { (bg_sum / bg_w) as f32 } else { p50 };

    // Target middle exposure: balanced bright modern exposure with backlit
    // and night-scene protection.
    let target_middle = -0.22f32;
    let is_night = p99 >= SCENE_WHITE_STOPS - 1.1 && p50 < target_middle - 2.6;
    let raw_ev = target_middle - middle;
    let mut global_ev = if raw_ev > 0.7 {
        0.7 + (raw_ev - 0.7) * 0.45
    } else {
        raw_ev * 0.65
    }
    .clamp(-1.10, 1.35);
    if is_night {
        global_ev = global_ev.min(0.45);
    }
    if global_ev > 0.0 {
        let room = (SCENE_WHITE_STOPS - 1.15 - p90).max(0.0);
        global_ev = global_ev.min(room);
    } else if global_ev < 0.0 {
        let floor_ev = (target_middle - 0.75 - p25).min(0.0);
        global_ev = global_ev.max(floor_ev);
        if has_face && face_mean < target_middle {
            global_ev = global_ev.max(-0.15);
        } else if has_subj && subj_mean < target_middle - 0.4 {
            global_ev = global_ev.max(-0.25);
        }
    }

    // 3. Multi-scale self-guided edge-aware luminance envelope on 128x96.
    // Preserves sharp boundaries (pagoda eaves, mountain ridges, silhouettes)
    // so local tone adaptation stays completely halo-free.
    let env_fine = guided_self(&cell_stops, gw, gh, 6, 0.55);
    let env_broad = guided_self(&cell_stops, gw, gh, 16, 1.25);

    let shadow_lift_strength = if is_night {
        0.25
    } else {
        ((-1.6 - p10) * 0.34 + 0.34).clamp(0.30, 1.10)
    };
    let highlight_pull_strength =
        ((p97 - (SCENE_WHITE_STOPS - 1.35)) * 0.46 + 0.26).clamp(0.24, 1.20);
    let base_contrast = (0.34 - (dr_stops - 5.0) * 0.018).clamp(0.18, 0.40);

    // Semantic regional tone offsets.
    let face_lift = if has_face {
        let face_after = face_mean + global_ev;
        ((-0.10 - face_after) * 0.75).clamp(-0.20, 1.60)
    } else {
        0.0
    };
    let subj_lift = if has_subj {
        let subj_after = subj_mean + global_ev;
        let backlit_bonus = if has_sky && sky_mean - subj_mean > 1.2 {
            0.35
        } else {
            0.0
        };
        ((-0.30 - subj_after) * 0.62 + backlit_bonus).clamp(-0.25, 1.25)
    } else {
        0.0
    };
    let sky_pull = if has_sky {
        let sky_after = sky_mean + global_ev;
        (-((sky_after - 0.10).max(0.0) * 0.58 + 0.24)).clamp(-1.45, -0.18)
    } else {
        0.0
    };
    let bg_ground = if has_subj && has_bg && bg_mean > subj_mean - 0.3 {
        -0.22f32
    } else {
        0.0
    };

    // Precompute the 33 input luminance stop values along the shaper axis.
    let z_stops_in: Vec<f32> = (0..gn)
        .map(|z| {
            let s = z as f32 / (gn - 1) as f32;
            let y = shaper_decode(s).max(1e-6);
            (y / MID_GREY).log2() + baseline
        })
        .collect();

    // 4. Synthesize all 12,288 local 33-entry tone curves in the PGTM.
    let mut pgtm = GainGrid::identity(gw_u16, gh_u16, DEFAULT_PGTM_ENTRIES);
    let local_strength = if is_night { 0.12 } else { 0.32 };

    for gy in 0..gh {
        for gx in 0..gw {
            let cell = gy * gw + gx;
            let w_sky = cell_sky[cell];
            let w_body = cell_subj[cell];
            let w_face = cell_face[cell];
            let w_bg = (1.0 - w_body).clamp(0.0, 1.0) * (1.0 - w_sky).clamp(0.0, 1.0);

            // Edge-aware local luminance deviation from scene middle:
            // lifts shadowed regions and pulls overbright regions cleanly.
            let env = 0.55 * env_fine[cell] + 0.45 * env_broad[cell];
            let spatial_ev = (-(env - middle) * local_strength).clamp(-0.60, 0.60);

            let region_ev = global_ev
                + spatial_ev * (1.0 - w_face * 0.5)
                + subj_lift * w_body * (1.0 - w_face * 0.65)
                + face_lift * w_face
                + sky_pull * w_sky
                + bg_ground * w_bg;

            let region_contrast = (base_contrast * (1.0 - w_face * 0.85)
                + 0.12 * w_sky
                + 0.08 * w_body * (1.0 - w_face)
                - 0.04 * w_face)
                .clamp(-0.20, 0.48);

            let base_idx = cell * gn;
            let mut prev_out = f32::NEG_INFINITY;
            for (z, &st_in) in z_stops_in.iter().enumerate() {
                let s_after = st_in + global_ev;
                // Anchor deep blacks (< -4.6 stops) so true blacks stay rich
                // black while mid-shadows open cleanly.
                let black_anchor = smoothstep(-4.6, -2.5, s_after);
                let sh_mask = black_anchor * (1.0 - smoothstep(-1.4, 0.25, s_after));
                // Smooth highlight recovery above mid grey.
                let hi_mask = smoothstep(0.15, 2.0, s_after);

                // Midtone S-curve contrast about pivot 0.0 stops, tapered in
                // shadows and highlights so it never fights shadow lift or
                // highlight rolloff.
                let mid_window = (1.0 - sh_mask * 0.55) * (1.0 - hi_mask * 0.60);
                let contrast_shift = (st_in.clamp(-2.5, 2.5)) * region_contrast * mid_window * 0.28;
                let anchored_region_ev = if region_ev > 0.0 {
                    region_ev * (0.25 + 0.75 * black_anchor)
                } else {
                    region_ev
                };

                let mut log_gain = (anchored_region_ev + shadow_lift_strength * sh_mask
                    - highlight_pull_strength * hi_mask
                    + contrast_shift)
                    .clamp(-2.0, 2.0);

                // Enforce monotonic tone curve along z (no tonal inversions).
                let mut out_st = st_in + log_gain;
                if z > 0 {
                    let min_step = 0.15 * (st_in - z_stops_in[z - 1]).max(0.0);
                    let floor_out = prev_out + min_step;
                    if out_st < floor_out {
                        out_st = floor_out;
                        log_gain = (out_st - st_in).clamp(-2.0, 2.0);
                    }
                }
                prev_out = out_st;
                pgtm.log_gains[base_idx + z] = log_gain;
            }
        }
    }

    // 5. Synthesize the 3 semantic 33^3 3D RGBTs and compact 256x192 masks
    // (restrained, natural Lightroom-style color).
    let base_vibrance = ((0.44 - mean_chroma) * 0.26 + 0.05).clamp(0.05, 0.13);
    let global_rgbt = build_rgbt(
        DEFAULT_RGBT_SIZE,
        RgbtRole::Global {
            base_vibrance,
            has_face,
        },
    );

    let (sky_rgbt, sky_mask) = if has_sky && let Some(m) = maps.sky.as_ref() {
        (
            Some(build_rgbt(
                DEFAULT_RGBT_SIZE,
                RgbtRole::Sky { base_vibrance },
            )),
            Some(resample_compact_mask(m, mw_u16, mh_u16)),
        )
    } else {
        (None, None)
    };

    // Combine Subject + Person masks directly in normalized (u, v) space so
    // differing model output sizes (e.g. Subject 1024x1024 vs SAM3 288x288)
    // merge cleanly without dropping either mask.
    let (subject_rgbt, subject_mask) =
        if has_subj && (maps.subject.is_some() || maps.person.is_some()) {
            (
                Some(build_rgbt(
                    DEFAULT_RGBT_SIZE,
                    RgbtRole::Subject {
                        base_vibrance,
                        has_face,
                    },
                )),
                Some(resample_compact_mask_union(
                    maps.subject.as_ref(),
                    maps.person.as_ref(),
                    mw_u16,
                    mh_u16,
                )),
            )
        } else {
            (None, None)
        };

    let mut map = AdaptiveMap {
        pgtm,
        global_rgbt,
        sky_rgbt,
        subject_rgbt,
        sky_mask,
        subject_mask,
    };
    map.quantize_f16();
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_backlit_portrait() -> (WorkingImage, SemanticMaps) {
        let (w, h) = (128, 96);
        let mut data = vec![0.0f32; w * h * 3];
        let mut sky = vec![0.0f32; w * h];
        let mut subj = vec![0.0f32; w * h];
        let mut face = vec![0.0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                let in_body = (44..84).contains(&x) && (32..92).contains(&y);
                let in_face = (54..74).contains(&x) && (36..54).contains(&y);
                let px = if in_face {
                    face[i] = 1.0;
                    subj[i] = 1.0;
                    [0.035, 0.025, 0.018]
                } else if in_body {
                    subj[i] = 1.0;
                    [0.022, 0.024, 0.028]
                } else if y < 48 {
                    sky[i] = 1.0;
                    [0.35, 0.55, 0.95]
                } else {
                    [0.06, 0.08, 0.05]
                };
                data[i * 3] = px[0];
                data[i * 3 + 1] = px[1];
                data[i * 3 + 2] = px[2];
            }
        }
        (
            WorkingImage {
                width: w,
                height: h,
                data,
            },
            SemanticMaps {
                subject: Some(Mask {
                    width: w,
                    height: h,
                    data: subj,
                }),
                sky: Some(Mask {
                    width: w,
                    height: h,
                    data: sky,
                }),
                person: None,
                face: Some(Mask {
                    width: w,
                    height: h,
                    data: face,
                }),
            },
        )
    }

    #[test]
    fn backlit_portrait_builds_pgtm_and_three_rgbts_lifting_face_and_pulling_sky() {
        let (scene, maps) = synthetic_backlit_portrait();
        let adaptive = build_adaptive_map(&scene, 0.0, &maps);
        assert_eq!(
            (
                adaptive.pgtm.width,
                adaptive.pgtm.height,
                adaptive.pgtm.entries
            ),
            (128, 96, 33)
        );
        assert_eq!(adaptive.global_rgbt.size, 33);
        assert!(adaptive.sky_rgbt.is_some());
        assert!(adaptive.subject_rgbt.is_some());
        assert_eq!(
            adaptive.sky_mask.as_ref().map(|m| (m.width, m.height)),
            Some((256, 192))
        );

        let luma = |p: [f32; 3]| LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2];
        let face_in = scene.pixel(64, 44);
        let face_out = adaptive.apply(64.5 / 128.0, 44.5 / 96.0, face_in, 1.0);
        assert!(
            luma(face_out) > luma(face_in) * 1.4,
            "face should lift significantly: in={} out={}",
            luma(face_in),
            luma(face_out)
        );

        let sky_in = scene.pixel(16, 12);
        let sky_out = adaptive.apply(16.5 / 128.0, 12.5 / 96.0, sky_in, 1.0);
        assert!(
            luma(sky_out) < luma(sky_in) * 0.9,
            "bright sky should pull down: in={} out={}",
            luma(sky_in),
            luma(sky_out)
        );
    }

    #[test]
    fn edge_aware_pgtm_adapts_spatially_without_semantic_masks() {
        let (w, h) = (128, 96);
        let mut data = vec![0.0f32; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                let px = if y < h / 2 {
                    [0.45, 0.48, 0.52]
                } else {
                    [0.025, 0.032, 0.042]
                };
                data[i] = px[0];
                data[i + 1] = px[1];
                data[i + 2] = px[2];
            }
        }
        let scene = WorkingImage {
            width: w,
            height: h,
            data,
        };
        let adaptive = build_adaptive_map(&scene, 0.0, &SemanticMaps::default());
        assert!(adaptive.sky_rgbt.is_none());
        assert!(adaptive.subject_rgbt.is_none());

        let luma = |p: [f32; 3]| LUMA[0] * p[0] + LUMA[1] * p[1] + LUMA[2] * p[2];
        let dark_in = scene.pixel(64, 76);
        let dark_out = adaptive.apply(0.5, 76.5 / 96.0, dark_in, 1.0);
        assert!(
            luma(dark_out) > luma(dark_in) * 1.4,
            "dark lower half should lift strongly: in={} out={}",
            luma(dark_in),
            luma(dark_out)
        );

        let bright_in = scene.pixel(64, 18);
        let bright_out = adaptive.apply(0.5, 18.5 / 96.0, bright_in, 1.0);
        assert!(
            luma(bright_out) < luma(bright_in) * 0.85,
            "bright upper half should pull down: in={} out={}",
            luma(bright_in),
            luma(bright_out)
        );
    }

    #[test]
    fn generated_adaptive_map_round_trips_bit_identically_through_bytes() {
        let (scene, maps) = synthetic_backlit_portrait();
        let adaptive = build_adaptive_map(&scene, 0.0, &maps);
        let bytes = adaptive.to_bytes().unwrap();
        let decoded = AdaptiveMap::from_bytes(&bytes).unwrap();
        assert_eq!(adaptive, decoded);
    }

    #[test]
    fn oklab_round_trip_is_exact_and_mismatched_subject_person_masks_union() {
        let ok = greycard_core::color::Oklab::for_working_space();
        for rgb in [
            [0.18, 0.18, 0.18],
            [0.45, 0.12, 0.08],
            [0.06, 0.35, 0.14],
            [0.08, 0.22, 0.65],
        ] {
            let back = oklab_to_rec2020(&ok, rec2020_to_oklab(&ok, rgb));
            for k in 0..3 {
                assert!(
                    (back[k] - rgb[k]).abs() < 1e-4,
                    "oklab mismatch channel {k}: in={} out={}",
                    rgb[k],
                    back[k]
                );
            }
        }

        // Subject at 64x64 (left half) + Person at 16x16 (right half) -> both preserved!
        let mut subj = Mask {
            width: 64,
            height: 64,
            data: vec![0.0; 64 * 64],
        };
        for y in 0..64 {
            for x in 0..32 {
                subj.data[y * 64 + x] = 1.0;
            }
        }
        let mut person = Mask {
            width: 16,
            height: 16,
            data: vec![0.0; 16 * 16],
        };
        for y in 0..16 {
            for x in 8..16 {
                person.data[y * 16 + x] = 1.0;
            }
        }
        let merged = resample_compact_mask_union(Some(&subj), Some(&person), 64, 48);
        assert!(merged.sample(0.2, 0.5) > 0.9, "subject region kept");
        assert!(merged.sample(0.8, 0.5) > 0.9, "person region kept");
    }

    #[test]
    fn aces_tone_inverse_and_fivek_lift_preserve_identity_and_anchor_blacks() {
        for x in [0.0f32, 0.01, 0.05, 0.18, 0.5, 1.0, 2.5] {
            let y = aces_tone(x);
            let back = inv_aces_tone(y);
            assert!(
                (back - x).abs() < 1e-4,
                "aces inverse mismatch at x={x}: y={y} back={back}"
            );
        }

        // Lifting an identity sRGB 33^3 LUT into working-space shaper RGBT
        // must remain near-identity across SDR colors and preserve pure black.
        let id_srgb = RgbTable3d::identity(DEFAULT_RGBT_SIZE);
        let lifted = lift_srgb_lut_to_working_rgbt(&id_srgb, 0.0);
        assert_eq!(lifted.sample([0.0, 0.0, 0.0]), [0.0, 0.0, 0.0]);
        for lin in [
            [0.05f32, 0.05, 0.05],
            [0.18, 0.18, 0.18],
            [0.35, 0.15, 0.10],
            [0.10, 0.25, 0.45],
        ] {
            let s_in = lin.map(shaper_encode);
            let s_out = lifted.sample(s_in);
            let lin_out = s_out.map(shaper_decode);
            for k in 0..3 {
                assert!(
                    (lin_out[k] - lin[k]).abs() < 0.008,
                    "identity FiveK lift drifted at {lin:?} ch {k}: out={lin_out:?}"
                );
            }
        }

        // High-DR scene with deep black corner: build_adaptive_map_with_fivek
        // must keep deep blacks anchored instead of lifting them to flat grey.
        let (w, h) = (128, 96);
        let mut data = vec![0.0f32; w * h * 3];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                let px = if y < h / 2 {
                    [1.2, 1.3, 1.5]
                } else if x < w / 2 {
                    [0.004, 0.004, 0.004] // deep black jacket
                } else {
                    [0.04, 0.045, 0.05] // mid shadow
                };
                data[i] = px[0];
                data[i + 1] = px[1];
                data[i + 2] = px[2];
            }
        }
        let scene = WorkingImage {
            width: w,
            height: h,
            data,
        };
        let map = build_adaptive_map_with_fivek(&scene, 0.0, &id_srgb);
        let black_in = [0.004, 0.004, 0.004];
        let black_out = map.apply(0.25, 0.75, black_in, 1.0);
        assert!(
            black_out[0] < 0.006,
            "deep black should stay anchored, got {black_out:?}"
        );
    }
}
