//! The brightness learned from a user's own DNGs: where a camera
//! maker's raw opens, per body and ISO, so that it opens as the DNG
//! Adobe DNG Converter makes of it does.
//!
//! A DNG says how bright it is meant (`BaselineExposure`) and a new edit
//! of it opens there ([`crate::baseline::file_lift`]). The raw it was
//! made from carries no such tag, and opens at its body's one number.
//! Adobe's tag is the same for every frame of a body at an ISO, so one
//! raw and its DNG say where the body's other raws at that ISO open too
//! ([`zero`]). The pairs are the user's, read when they ask for it
//! (`greycard_edit_io::learn`), and so is the file
//! the numbers go in ([`store_path`]): none ships with greycard, and
//! with no file every raw opens at its body's number. The editor learns
//! from Raw brightness in its Settings, and goes by the new numbers at once
//! ([`follow`]).
//!
//! A learned number reaches a frame as a DNG's own tag does, through the
//! start of a new edit ([`crate::Edit::learned_lift`]), so an edit made
//! before it was learned does not move. It is kept apart from
//! [`crate::Edit::lift`] so that a camera profile's own tone curve knows
//! the zero for the DNG's, and reads the raw where it reads the DNG
//! ([`crate::baseline::adobe_lift`]).
//!
//! Only the ISOs learned are answered for: a body's tag can step up and
//! back down between two ISOs (an R5 Mark II's is 0.43 at 100, 0.52 from
//! 125 to 250, and 0.35 from 400), so an ISO between two learned says
//! nothing.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::baseline::{FILE_LIFT_FLOOR, for_make_model, key, lift, of_tag};

/// The version of the file this build writes, and the last it reads.
const VERSION: u32 = 1;

/// The zeros learned, in stops: a body as the library names it
/// (`camera_name`), then an ISO. A zero and not a lift, so a change to a
/// body's own number ([`crate::baseline::BODIES`]) does not move it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Learned {
    version: u32,
    cameras: BTreeMap<String, BTreeMap<u32, f32>>,
}

/// The zero a raw opens at to be as bright as its DNG, in stops: where
/// the DNG opens ([`of_tag`]), on the raw's own scale. A sample is
/// divided by its file's white less black, so the same sample reads
/// `dng_range / raw_range` times as bright in the raw as in the DNG, and
/// that comes off. So do the stops the raw's own dynamic range setting
/// lifts it (`capture`, a Fujifilm DR200's one), which Adobe's tag has
/// in it and a new edit adds by itself. None for a range that is no
/// range.
pub fn zero(tag: f32, dng_range: f32, raw_range: f32, capture: f32) -> Option<f32> {
    let zero = of_tag(tag) - (dng_range / raw_range).log2() - capture;
    (dng_range > 0.0 && raw_range > 0.0 && zero.is_finite()).then_some(zero)
}

impl Learned {
    pub fn is_empty(&self) -> bool {
        self.cameras.is_empty()
    }

    /// Each body learned, by name, and its ISOs in order.
    pub fn bodies(&self) -> impl Iterator<Item = (&str, Vec<u32>)> {
        self.cameras
            .iter()
            .map(|(name, isos)| (name.as_str(), isos.keys().copied().collect()))
    }

    /// The zero learned for `camera` at `iso`, the names compared as the
    /// tables compare them ([`key`]).
    pub fn zero_of(&self, camera: &str, iso: u32) -> Option<f32> {
        let want = key(camera);
        self.cameras
            .iter()
            .find(|(name, _)| key(name) == want)
            .and_then(|(_, isos)| isos.get(&iso))
            .copied()
            .filter(|z| z.is_finite())
    }

    /// Keep `zero` for `camera` at `iso`, in hundredths of a stop, over
    /// the one there was, which is returned.
    pub fn set(&mut self, camera: &str, iso: u32, zero: f32) -> Option<f32> {
        let want = key(camera);
        let name = self
            .cameras
            .keys()
            .find(|name| key(name) == want)
            .cloned()
            .unwrap_or_else(|| camera.to_string());
        let zero = (zero * 100.0).round() / 100.0;
        self.cameras.entry(name).or_default().insert(iso, zero)
    }

    /// The stops a new edit of a maker's raw from `make` and `model` at
    /// `iso` opens over its body's number: the zero learned less that
    /// number, in hundredths, by the rule a DNG's own tag goes by
    /// ([`crate::baseline::file_lift`]). None for an ISO not learned.
    pub fn lift_for(&self, make: &str, model: &str, iso: Option<u32>) -> Option<f32> {
        if self.is_empty() {
            return None;
        }
        let camera = greycard_core::raw::camera_name(make, model);
        let stops = self.zero_of(&camera, iso?)? - for_make_model(make, model);
        let stops = (stops * 100.0).round() / 100.0;
        lift((stops.abs() >= FILE_LIFT_FLOOR).then_some(stops))
    }

    /// The numbers in the file at `path`: none for no file. A file that
    /// will not read, or that a later build wrote, is an error, so that
    /// nothing is written over it.
    pub fn read(path: &Path) -> io::Result<Self> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e),
        };
        let read: Self = serde_json::from_slice(&bytes)?;
        if read.version > VERSION {
            return Err(io::Error::other(format!(
                "version {} is from a later greycard",
                read.version
            )));
        }
        Ok(read)
    }

    /// Write the numbers to `path`, whole or not at all.
    pub fn write(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let now = Self {
            version: VERSION,
            cameras: self.cameras.clone(),
        };
        let mut text = serde_json::to_string_pretty(&now)?;
        text.push('\n');
        // A name of its own: the editor and the command line may write
        // at once.
        let beside = path.with_extension(format!("json.{}.part", std::process::id()));
        let written = std::fs::File::create(&beside)
            .and_then(|mut file| {
                io::Write::write_all(&mut file, text.as_bytes())?;
                greycard_core::fs::sync_file(&file, &beside, true)
            })
            .and_then(|()| greycard_core::fs::rename_into_place(&beside, path));
        if written.is_err() {
            let _ = std::fs::remove_file(&beside);
        }
        written
    }
}

/// `$XDG_CONFIG_HOME/greycard/baselines.json` when that is set, else
/// `greycard/baselines.json` under the platform's configuration
/// directory: `~/.config` on Linux, `~/Library/Application Support` on
/// macOS, `%APPDATA%` on Windows.
pub fn store_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(dirs::config_dir)?;
    Some(base.join("greycard").join("baselines.json"))
}

static USER: LazyLock<RwLock<Arc<Learned>>> = LazyLock::new(RwLock::default);

/// Take the user's file, as the program starts and before it opens a
/// frame. A program that does not call it (a test) has learned nothing.
/// A file that will not read is said in the log, and nothing is learned.
pub fn follow_user_file() {
    let Some(path) = store_path() else { return };
    let learned = Learned::read(&path).unwrap_or_else(|e| {
        log::warn!("{}: {e}; nothing learned", path.display());
        Learned::default()
    });
    follow(learned);
}

/// Go by `learned` from here on: every start asked for after this takes
/// it. A frame already held keeps the start it was given until its
/// holder asks again.
pub fn follow(learned: Learned) {
    *USER.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(learned);
}

/// The numbers the process goes by ([`follow`]).
pub fn user() -> Arc<Learned> {
    USER.read().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::baseline::{DEFAULT, NEUTRAL};

    /// The same light through both files comes out as bright: a sample
    /// normalized by each file's levels and brightened by its zero, the
    /// DNG's by its tag, the raw's by the zero learned and its own
    /// dynamic range's stops.
    #[test]
    fn a_raw_at_its_learned_zero_is_as_bright_as_its_dng() {
        // (tag, DNG black and white, raw black and white, DR stops)
        for (tag, dng, raw, capture) in [
            (
                0.43_f32,
                (512.0_f32, 16384.0_f32),
                (512.0_f32, 14008.0_f32),
                0.0_f32,
            ),
            (0.35, (512.0, 16384.0), (512.0, 16383.0), 0.0),
            (1.02, (1023.0, 16383.0), (1022.0, 15871.0), 1.0),
            (-0.25, (4267.0, 65535.0), (4096.0, 65535.0), 0.0),
        ] {
            let zero = zero(tag, dng.1 - dng.0, raw.1 - raw.0, capture).unwrap();
            let light = 1200.0;
            let in_dng = light / (dng.1 - dng.0) * (NEUTRAL + tag).exp2();
            let in_raw = light / (raw.1 - raw.0) * (zero + capture).exp2();
            assert!(
                (in_dng / in_raw - 1.0).abs() < 1e-5,
                "{tag}: {in_dng} {in_raw}"
            );
        }
        assert_eq!(zero(0.3, 0.0, 1.0, 0.0), None);
        assert_eq!(zero(0.3, 1.0, -1.0, 0.0), None);
        assert_eq!(zero(f32::NAN, 1.0, 1.0, 0.0), None);
    }

    /// Nothing learned lifts nothing. What is learned answers for its
    /// body at its ISO alone, by the body's name however it is spelled,
    /// and under the floor is none.
    #[test]
    fn a_lift_is_for_a_body_and_an_iso_learned() {
        let mut l = Learned::default();
        assert!(l.is_empty());
        assert_eq!(l.lift_for("Canon", "Canon EOS R5m2", Some(100)), None);
        assert_eq!(l.set("Canon EOS R5m2", 100, 0.6402), None);
        assert_eq!(l.set("canon eos r5M2", 100, 0.651), Some(0.64));
        l.set("Canon EOS R5m2", 400, DEFAULT + 0.02);
        let at = |iso| l.lift_for("Canon", "Canon EOS R5m2", iso);
        assert_eq!(at(Some(100)), Some(-0.15));
        assert_eq!(at(Some(200)), None, "between two learned");
        assert_eq!(at(Some(400)), None, "under the floor");
        assert_eq!(at(None), None);
        assert_eq!(l.lift_for("Canon", "Canon EOS R5", Some(100)), None);
    }

    /// The file comes back as it was written, no file is nothing
    /// learned, and a file that will not read, or a later build's, is
    /// an error rather than nothing, so it is not written over.
    #[test]
    fn the_file_goes_round() {
        let dir = greycard_core::testing::Scratch::new("learned-file");
        let path = dir.path().join("greycard").join("baselines.json");
        assert!(Learned::read(&path).unwrap().is_empty());
        let mut l = Learned::default();
        l.set("Sony ILCE-7RM5", 100, 0.62);
        l.set("Sony ILCE-7RM5", 12800, 0.6);
        let bodies: Vec<_> = l.bodies().collect();
        assert_eq!(bodies, [("Sony ILCE-7RM5", vec![100, 12800])]);
        l.write(&path).unwrap();
        let back = Learned::read(&path).unwrap();
        assert_eq!(back.zero_of("SONY ILCE-7RM5", 12800), Some(0.6));
        assert_eq!(back.cameras, l.cameras);
        std::fs::write(&path, r#"{"version": 2, "cameras": {}}"#).unwrap();
        assert!(Learned::read(&path).is_err());
        std::fs::write(&path, "not json").unwrap();
        assert!(Learned::read(&path).is_err());
    }
}
