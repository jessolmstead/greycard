//! Adaptive Color generation on the worker's [`Ai`]:
//!
//! - When the lightweight (~2.4 MB, Apache-2.0) MIT-Adobe FiveK
//!   `Image-Adaptive-3DLUT` model ([`greycard_ai::ADAPTIVE_COLOR`]) and ONNX
//!   Runtime are available, runs the CNN classifier on a 256×256 neutral
//!   preview to predict the image-adaptive `33³` sRGB 3D LUT, lifts it into
//!   scene-referred linear Rec.2020 shaper space, and pairs it with a gentle
//!   local-only `128 × 96 × 33` self-guided edge-aware PGTM
//!   (`semantic_masks = true`, indicating neural model used).
//! - When the model or runtime is not downloaded yet:
//!   - If `require_models` is `false` (default activation / open / export),
//!     falls back immediately to building the restrained offline
//!     `128 × 96 × 33` PGTM + `33³` Global RGBT (`semantic_masks = false`).
//!   - If `require_models` is `true` (user clicked "Download model..."),
//!     returns [`AdaptiveError::NeedsModel`] for `&ADAPTIVE_COLOR` so the
//!     window opens the model download menu.

use std::path::Path;
use std::sync::Arc;

use greycard_ai::ADAPTIVE_COLOR;
use greycard_ai::adaptive::{
    AdaptiveLut, SemanticMaps, build_adaptive_map, build_adaptive_map_with_fivek,
    prepare_fivek_input,
};
use greycard_core::adaptive_map::AdaptiveMap;
use greycard_core::image::WorkingImage;
use greycard_edit::Edit;
use greycard_edit::adaptive::{StoredAdaptive, upstream_hash, write_aside};
use greycard_render::finish::Source;

use super::*;

/// Outcome of an adaptive profile generation attempt on [`Ai`].
#[derive(Debug)]
pub enum AdaptiveError {
    /// The Adaptive Color ONNX model (`ADAPTIVE_COLOR`, ~2.4 MB) or ONNX
    /// Runtime is not installed yet: the window should prompt to download it.
    NeedsModel(&'static Model),
    /// Generation failed for another reason (runtime unavailable,
    /// inference failure, or aside I/O error).
    Failed(String),
}

impl Ai {
    /// Whether the Adaptive Color FiveK ONNX model is missing from the store.
    pub fn adaptive_missing_models(&mut self) -> Result<Vec<&'static Model>, String> {
        self.follow_user_store();
        if self.providers.is_empty() && greycard_ai::runtime::status().is_ok() {
            self.providers = Provider::available();
        }
        let Some(store) = self.store.as_ref() else {
            return Err("no model cache folder".into());
        };
        if store.have(&ADAPTIVE_COLOR) {
            Ok(Vec::new())
        } else {
            Ok(vec![&ADAPTIVE_COLOR])
        }
    }

    /// Generate (or regenerate) the adaptive map (PGTM + 3D RGBT)
    /// for `file` from its uncropped developed linear Rec.2020 `scene` (at
    /// `turn` quarter turns clockwise) and `kind`, canonicalize to
    /// `turn = 0`, write the `.greycard/<raw>.adaptive.gcap` companion
    /// aside, and return the canonical [`StoredAdaptive`].
    ///
    /// When `require_models` is `false` and the FiveK model/runtime are
    /// absent, gracefully builds the restrained offline PGTM + Global RGBT
    /// (`semantic_masks = false`). When `require_models` is `true`, returns
    /// [`AdaptiveError::NeedsModel`] if the model or fetchable runtime is
    /// missing.
    #[allow(clippy::too_many_arguments)]
    pub fn generate_adaptive(
        &mut self,
        file: &Path,
        scene: &WorkingImage,
        kind: Source,
        edit: &Edit,
        analyzed_edit: &Edit,
        turn: u8,
        require_models: bool,
    ) -> Result<StoredAdaptive, AdaptiveError> {
        if kind.is_film() {
            return Err(AdaptiveError::Failed(
                "adaptive profiles cannot be generated while Film is active".into(),
            ));
        }
        if !kind.is_scene() {
            return Err(AdaptiveError::Failed(
                "adaptive profiles apply to raw files only".into(),
            ));
        }
        if !edit.adaptive.is_active() {
            return Err(AdaptiveError::Failed("adaptive profile is off".into()));
        }

        let baseline = kind.lifted(analyzed_edit).baseline(&analyzed_edit.light);

        let missing = self.adaptive_missing_models();
        let runtime_status = greycard_ai::runtime::status();
        let store_opt = self.store.clone();

        let model_ready = matches!(&missing, Ok(m) if m.is_empty())
            && runtime_status.is_ok()
            && store_opt.is_some();

        let (oriented, used_neural) = if model_ready {
            let store = store_opt.unwrap();
            if self.adaptive_lut.is_none() {
                let providers = if self.providers.is_empty() {
                    vec![Provider::Cpu]
                } else {
                    self.providers.clone()
                };
                let loaded = AdaptiveLut::load(&store, &providers).map_err(|e| {
                    AdaptiveError::Failed(format!("loading Adaptive Color model: {e}"))
                })?;
                tracing::info!(
                    "Adaptive Color FiveK model loaded on {:?}",
                    loaded.provider()
                );
                self.adaptive_lut = Some(loaded);
            }
            let input = prepare_fivek_input(scene, baseline);
            let (srgb_lut, weights) = self
                .adaptive_lut
                .as_mut()
                .unwrap()
                .predict_srgb_lut(input)
                .map_err(|e| AdaptiveError::Failed(format!("running Adaptive Color model: {e}")))?;
            tracing::info!(
                "Adaptive Color FiveK {}: basis weights [{:.3}, {:.3}, {:.3}]",
                file.display(),
                weights[0],
                weights[1],
                weights[2]
            );
            (
                build_adaptive_map_with_fivek(scene, baseline, &srgb_lut),
                true,
            )
        } else if require_models {
            match missing {
                Ok(m) if !m.is_empty() => return Err(AdaptiveError::NeedsModel(m[0])),
                Err(why) => return Err(AdaptiveError::Failed(why)),
                Ok(_) => {}
            }
            if let Err(why) = runtime_status {
                if greycard_ai::runtime::fetchable().is_some() {
                    return Err(AdaptiveError::NeedsModel(&ADAPTIVE_COLOR));
                }
                return Err(AdaptiveError::Failed(why.to_string()));
            }
            return Err(AdaptiveError::Failed(
                "Adaptive Color model is not available".into(),
            ));
        } else {
            tracing::info!(
                "Adaptive Color {}: FiveK model or runtime unavailable; building restrained offline PGTM + Global RGBT",
                file.display()
            );
            (
                build_adaptive_map(scene, baseline, &SemanticMaps::default()),
                false,
            )
        };

        // Canonicalize to `turn = 0` on disk so rotating a frame later
        // with `[` / `]` rotates PGTM cleanly without needing regeneration.
        let canonical = oriented.turned((4 - (turn % 4)) % 4);
        let stored = StoredAdaptive {
            version: edit.adaptive.resolved_version().to_string(),
            upstream_hash: upstream_hash(analyzed_edit),
            semantic_masks: used_neural,
            map: canonical,
        };
        if let Err(e) = write_aside(file, &stored) {
            tracing::warn!(
                "adaptive aside {}: {e}; using in-memory map only",
                file.display()
            );
        }
        Ok(stored)
    }
}

/// Lightweight header-only check for an existing adaptive aside for
/// `file` matching `edit` (no zlib decompression). Returns
/// `(upstream_hash, used_neural)` if present.
pub fn has_cached_adaptive(file: &Path, edit: &Edit) -> Option<(u64, bool)> {
    if !edit.adaptive.is_active() {
        return None;
    }
    let header =
        greycard_edit::adaptive::read_aside_header(file, edit.adaptive.resolved_version())?;
    Some((header.upstream_hash, header.semantic_masks))
}

/// Read an existing canonical (`turn = 0`) adaptive aside for `file`
/// matching `edit`, or return `None` when not yet built.
/// Returns `(map, upstream_hash, used_neural)`.
pub fn cached_adaptive(file: &Path, edit: &Edit) -> Option<(Arc<AdaptiveMap>, u64, bool)> {
    if !edit.adaptive.is_active() {
        return None;
    }
    let stored = greycard_edit::adaptive::read_aside(file, edit.adaptive.resolved_version())?;
    Some((
        Arc::new(stored.map),
        stored.upstream_hash,
        stored.semantic_masks,
    ))
}

/// Read an existing adaptive aside for `file` matching `edit`, oriented
/// clockwise by `turn` quarter turns to match the frame's developed
/// image. Returns `(map, upstream_hash, used_neural)`.
pub fn cached_adaptive_at(
    file: &Path,
    edit: &Edit,
    turn: u8,
) -> Option<(Arc<AdaptiveMap>, u64, bool)> {
    let (map, hash, semantic_masks) = cached_adaptive(file, edit)?;
    let q = turn % 4;
    if q == 0 {
        Some((map, hash, semantic_masks))
    } else {
        Some((Arc::new(map.turned(q)), hash, semantic_masks))
    }
}
