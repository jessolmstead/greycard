//! Adaptive Color profile: an image-aware scene-referred base rendering
//! sitting underneath the user's develop sliders, with a single Amount
//! slider (`0..=2`, displayed as `0%`–`200%`, default `100%`).
//!
//! The sidecar JSON stores only the user's intent (`enabled`, `amount`,
//! `version`, and a local `revision` counter bumped on manual Update).
//! The computed Adobe-style [`AdaptiveMap`] (`128 × 96 × 33` Profile
//! Gain Table Map + `33³` Global/Sky/Subject 3D RGBTs + `256 × 192`
//! semantic masks) is stored as a compressed companion aside under
//! `.greycard/<raw>.adaptive.gcap` so reopening, exporting, and
//! transferring a folder across machines render pixel-identically in
//! 0 ms without requiring the AI models to be installed.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use greycard_core::adaptive_map::AdaptiveMap;
use serde::{Deserialize, Serialize};

use crate::SIDECAR_FOLDER;

/// Hard upper bound on `.gcap` aside file size on disk (16 MiB; a full
/// `128×96×33` PGTM + 3 × `33³` RGBTs + `256×192` masks is ~400–650 KB
/// compressed) so a corrupt or hostile file cannot exhaust memory.
const MAX_ASIDE_BYTES: u64 = 16 * 1024 * 1024;

/// Per-process sequence counter for atomic aside temp filenames so
/// concurrent writers in the same process never collide.
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Stage 1 generator version (`128×96×33` edge-aware PGTM + `33³`
/// Global/Sky/Subject RGBTs).
pub const SEMANTIC_V1: &str = "pgtm-rgbt-v1";

/// Default Amount (100%).
pub const DEFAULT_AMOUNT: f32 = 1.0;

/// Minimum and maximum Amount (0% to 200%).
pub const MIN_AMOUNT: f32 = 0.0;
pub const MAX_AMOUNT: f32 = 2.0;

/// Envelope magic and version for the companion `.gcap` aside file.
const ASIDE_MAGIC: &[u8; 4] = b"GCAP";
const ASIDE_VERSION: u8 = 2;
const ASIDE_FLAG_SEMANTIC_MASKS: u8 = 1 << 0;
const MAX_VERSION_LEN: usize = 64;

/// The Adaptive Color settings kept in an [`crate::Edit`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Adaptive {
    #[serde(default, skip_serializing_if = "is_false")]
    pub enabled: bool,
    /// Strength of Adaptive Color (`0.0..=2.0`, default `1.0`).
    #[serde(default = "default_amount", skip_serializing_if = "is_default_amount")]
    pub amount: f32,
    /// Generator version tag (e.g. `"pgtm-rgbt-v1"`, or a future neural
    /// model tag). Empty when off and never set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub version: String,
    /// Bumped each time the user clicks Update so history and keys
    /// distinguish a regenerated map from the prior one. Not carried
    /// across frames by presets, copy/paste, or sync.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub revision: u32,
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn default_amount() -> f32 {
    DEFAULT_AMOUNT
}

fn is_default_amount(v: &f32) -> bool {
    (*v - DEFAULT_AMOUNT).abs() < 1e-6
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

impl Default for Adaptive {
    fn default() -> Self {
        Self {
            enabled: false,
            amount: DEFAULT_AMOUNT,
            version: String::new(),
            revision: 0,
        }
    }
}

impl Adaptive {
    /// Whether this edit leaves Adaptive Color untouched (omitted
    /// from sidecar JSON so untouched files write byte for byte).
    pub fn is_default(&self) -> bool {
        !self.enabled
            && is_default_amount(&self.amount)
            && self.version.is_empty()
            && self.revision == 0
    }

    /// Whether Adaptive Color is active on this edit.
    pub fn is_active(&self) -> bool {
        self.enabled
    }

    /// Clamped amount (`0.0..=2.0`).
    pub fn effective_amount(&self) -> f32 {
        if self.amount.is_finite() {
            self.amount.clamp(MIN_AMOUNT, MAX_AMOUNT)
        } else {
            DEFAULT_AMOUNT
        }
    }

    /// The generator version to use when active, defaulting to
    /// [`SEMANTIC_V1`] if empty.
    pub fn resolved_version(&self) -> &str {
        if self.version.is_empty() {
            SEMANTIC_V1
        } else {
            &self.version
        }
    }

    /// Switch Adaptive Color on or off from the panel, stamping
    /// [`SEMANTIC_V1`] when turning on for the first time.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if enabled && self.version.is_empty() {
            self.version = SEMANTIC_V1.to_string();
        }
    }

    /// Intent carried by a preset, paste, or sync: preserves enabled,
    /// amount, and generator version, and resets `revision` to 0 so
    /// each target frame generates its own map lazily.
    pub fn carried(&self) -> Self {
        Self {
            enabled: self.enabled,
            amount: self.effective_amount(),
            version: if !self.enabled {
                String::new()
            } else {
                self.resolved_version().to_string()
            },
            revision: 0,
        }
    }

    /// Whether two edits carry the same adaptive intent (ignoring
    /// per-frame `revision`).
    pub fn same_intent(&self, other: &Self) -> bool {
        self.enabled == other.enabled
            && (self.effective_amount() - other.effective_amount()).abs() < 1e-5
            && (!self.enabled || self.resolved_version() == other.resolved_version())
    }
}

/// Companion aside record stored under `.greycard/` beside a raw frame.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredAdaptive {
    pub version: String,
    /// Hash of the upstream develop settings (WB + Camera DCP + lift +
    /// own_render) when the map was computed, so the UI knows when
    /// upstream settings have drifted and Update is relevant.
    pub upstream_hash: u64,
    /// Whether AI semantic masks (`Subject` + `Sky` + `People`) ran
    /// when building this map, or `false` when it fell back to the
    /// Global PGTM + Global RGBT because models were not downloaded.
    pub semantic_masks: bool,
    pub map: AdaptiveMap,
}

impl StoredAdaptive {
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        let ver_bytes = self.version.as_bytes();
        if ver_bytes.len() > MAX_VERSION_LEN {
            return Err("adaptive version tag too long".into());
        }
        let map_bytes = self.map.to_bytes()?;
        let mut out = Vec::with_capacity(4 + 1 + 1 + 1 + ver_bytes.len() + 8 + map_bytes.len());
        out.extend_from_slice(ASIDE_MAGIC);
        out.push(ASIDE_VERSION);
        out.push(if self.semantic_masks {
            ASIDE_FLAG_SEMANTIC_MASKS
        } else {
            0
        });
        out.push(ver_bytes.len() as u8);
        out.extend_from_slice(ver_bytes);
        out.extend_from_slice(&self.upstream_hash.to_le_bytes());
        out.extend_from_slice(&map_bytes);
        Ok(out)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < 4 + 1 + 1 + 1 + 8 {
            return Err("adaptive aside file is truncated".into());
        }
        if &bytes[0..4] != ASIDE_MAGIC {
            return Err("not an adaptive aside file".into());
        }
        let ver = bytes[4];
        if ver != ASIDE_VERSION {
            return Err(format!("unsupported adaptive aside version {ver}"));
        }
        let flags = bytes[5];
        let semantic_masks = (flags & ASIDE_FLAG_SEMANTIC_MASKS) != 0;
        let vlen = usize::from(bytes[6]);
        if vlen > MAX_VERSION_LEN || bytes.len() < 7 + vlen + 8 {
            return Err("corrupt adaptive aside header".into());
        }
        let version = std::str::from_utf8(&bytes[7..7 + vlen])
            .map_err(|_| "invalid UTF-8 in adaptive version tag")?
            .to_string();
        let hash_at = 7 + vlen;
        let upstream_hash = u64::from_le_bytes(
            bytes[hash_at..hash_at + 8]
                .try_into()
                .map_err(|_| "truncated upstream hash")?,
        );
        let map = AdaptiveMap::from_bytes(&bytes[hash_at + 8..])?;
        Ok(Self {
            version,
            upstream_hash,
            semantic_masks,
            map,
        })
    }
}

/// Companion `.greycard/` aside path for `raw`:
/// `<dir>/.greycard/<raw_filename>.adaptive.gcap`.
pub fn aside_path(raw: &Path) -> Option<PathBuf> {
    let name = raw.file_name()?.to_string_lossy();
    let dir = raw
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(|p| p.join(SIDECAR_FOLDER))
        .unwrap_or_else(|| PathBuf::from(SIDECAR_FOLDER));
    Some(dir.join(format!("{name}.adaptive.gcap")))
}

/// Lightweight header metadata parsed from a `.gcap` aside without
/// reading or decompressing the zlib map payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AsideHeader {
    pub version: String,
    pub upstream_hash: u64,
    pub semantic_masks: bool,
}

/// Read only the header of `raw`'s companion adaptive aside (<= 79 bytes,
/// no zlib decompression) if it exists and matches `expected_version`.
pub fn read_aside_header(raw: &Path, expected_version: &str) -> Option<AsideHeader> {
    const HEADER_CAP: u64 = (7 + MAX_VERSION_LEN + 8) as u64;
    let path = aside_path(raw)?;
    let file = fs::File::open(&path).ok()?;
    let len = file.metadata().ok()?.len();
    if !(7 + 8..=MAX_ASIDE_BYTES).contains(&len) {
        return None;
    }
    let mut bytes = Vec::with_capacity(HEADER_CAP as usize);
    file.take(HEADER_CAP).read_to_end(&mut bytes).ok()?;
    if bytes.len() < 7 + 8 || &bytes[0..4] != ASIDE_MAGIC || bytes[4] != ASIDE_VERSION {
        return None;
    }
    let flags = bytes[5];
    let semantic_masks = (flags & ASIDE_FLAG_SEMANTIC_MASKS) != 0;
    let vlen = usize::from(bytes[6]);
    if vlen > MAX_VERSION_LEN || bytes.len() < 7 + vlen + 8 {
        return None;
    }
    let version = std::str::from_utf8(&bytes[7..7 + vlen]).ok()?.to_string();
    if !expected_version.is_empty() && version != expected_version {
        return None;
    }
    let hash_at = 7 + vlen;
    let upstream_hash = u64::from_le_bytes(bytes[hash_at..hash_at + 8].try_into().ok()?);
    Some(AsideHeader {
        version,
        upstream_hash,
        semantic_masks,
    })
}

/// Read `raw`'s companion adaptive aside if it exists, decodes cleanly,
/// and matches `expected_version` (when non-empty).
pub fn read_aside(raw: &Path, expected_version: &str) -> Option<StoredAdaptive> {
    let path = aside_path(raw)?;
    let file = fs::File::open(&path).ok()?;
    if file.metadata().ok()?.len() > MAX_ASIDE_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_ASIDE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_ASIDE_BYTES {
        return None;
    }
    let stored = StoredAdaptive::from_bytes(&bytes).ok()?;
    if !expected_version.is_empty() && stored.version != expected_version {
        return None;
    }
    Some(stored)
}

/// Atomically write `stored` into `raw`'s `.greycard/` adaptive aside.
pub fn write_aside(raw: &Path, stored: &StoredAdaptive) -> io::Result<PathBuf> {
    let path = aside_path(raw).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "raw path has no filename for adaptive aside",
        )
    })?;
    let bytes = stored
        .to_bytes()
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("gcap.{}.{}.tmp", std::process::id(), seq));
    let written = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(&bytes)?;
        let _ = greycard_core::fs::sync_file(&f, &tmp, false);
        drop(f);
        greycard_core::fs::rename_into_place(&tmp, &path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written?;
    Ok(path)
}

/// Compute a deterministic hash of the upstream develop inputs that
/// Adaptive Color reads when frozen (WB, Camera DCP, lift, own_render).
pub fn upstream_hash(edit: &crate::Edit) -> u64 {
    let mut hasher = blake3::Hasher::new();
    if let Ok(wb) = serde_json::to_vec(&edit.white_balance) {
        hasher.update(&wb);
    }
    hasher.update(edit.camera.profile.name().as_bytes());
    hasher.update(&[u8::from(edit.camera.look_table)]);
    if let Some(lift) = edit.lift {
        hasher.update(&[1]);
        hasher.update(&lift.to_bits().to_le_bytes());
    } else {
        hasher.update(&[0]);
    }
    if let Some(own) = edit.own_render {
        hasher.update(&[1, u8::from(own)]);
    } else {
        hasher.update(&[0]);
    }
    let digest = hasher.finalize();
    u64::from_le_bytes(digest.as_bytes()[0..8].try_into().unwrap())
}

#[cfg(test)]
mod tests {
    use super::*;
    use greycard_core::testing::Scratch;

    #[test]
    fn default_adaptive_is_omitted_from_edit_json() {
        let edit = crate::Edit::default();
        assert!(edit.adaptive.is_default());
        let json = edit.to_json();
        assert!(!json.contains("adaptive"), "{json}");
    }

    #[test]
    fn carried_copies_intent_without_revision() {
        let a = Adaptive {
            enabled: true,
            amount: 1.35,
            version: SEMANTIC_V1.into(),
            revision: 7,
        };
        let c = a.carried();
        assert!(c.enabled);
        assert!((c.amount - 1.35).abs() < 1e-6);
        assert_eq!(c.version, SEMANTIC_V1);
        assert_eq!(c.revision, 0);
        assert!(a.same_intent(&c));
    }

    #[test]
    fn aside_round_trips_under_greycard_folder() {
        let scratch = Scratch::new("adaptive-aside");
        let raw = scratch.path().join("IMG_0001.CR3");
        let mut map = AdaptiveMap::identity(true);
        let idx = map.pgtm.index(10, 12, 16);
        map.pgtm.log_gains[idx] = 0.65;
        map.quantize_f16();
        let stored = StoredAdaptive {
            version: SEMANTIC_V1.into(),
            upstream_hash: 0x1234_5678_9abc_def0,
            semantic_masks: true,
            map,
        };
        let path = write_aside(&raw, &stored).unwrap();
        assert!(path.starts_with(scratch.path().join(SIDECAR_FOLDER)));
        let header = read_aside_header(&raw, SEMANTIC_V1).unwrap();
        assert_eq!(header.version, SEMANTIC_V1);
        assert_eq!(header.upstream_hash, stored.upstream_hash);
        assert!(header.semantic_masks);
        assert!(read_aside_header(&raw, "other-v2").is_none());
        let read = read_aside(&raw, SEMANTIC_V1).unwrap();
        assert_eq!(read, stored);
        assert!(read_aside(&raw, "other-v2").is_none());
    }

    #[test]
    fn oversized_aside_is_rejected_without_reading() {
        let scratch = Scratch::new("adaptive-oversized");
        let raw = scratch.path().join("IMG_0002.CR3");
        let path = aside_path(&raw).unwrap();
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let f = fs::File::create(&path).unwrap();
        f.set_len(MAX_ASIDE_BYTES + 1).unwrap();
        assert!(read_aside(&raw, SEMANTIC_V1).is_none());
    }
}
