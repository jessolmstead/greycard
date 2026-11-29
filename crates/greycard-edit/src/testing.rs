//! Helpers the test modules share.

use std::path::PathBuf;
use std::sync::Arc;

use greycard_core::color::Profile;
use greycard_core::lut;

use crate::{DisplayCurve, Edit, Loader};

/// A loader that fails the test when asked for anything: for what
/// names no file.
pub(crate) struct Unasked;

impl Loader for Unasked {
    fn profile(&self, name: &str) -> Option<Arc<Profile>> {
        panic!("asked for the profile {name:?}")
    }

    fn look(&self, name: &str, _: f32, _: DisplayCurve) -> Option<lut::Look> {
        panic!("asked for the look {name:?}")
    }
}

thread_local! {
    /// This thread's clock, for the times a state's moves stamp
    /// (`versions::now`): none, the system's.
    pub(crate) static CLOCK: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    /// This thread's install id (`sync::install`): none, the process's.
    pub(crate) static INSTALL: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
    /// This thread's process (`process_now`): none, the build's.
    pub(crate) static PROCESS: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
    /// This thread's next made id (`versions::random_id`): none, random.
    pub(crate) static IDS: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// `f` with this thread's clock at `at`, its install id `install`, and
/// its made ids counted from one, all put back after: what a fixture is
/// written under, so no wall clock, no real id, and nothing at random
/// lands in it. The process is 1 too: a fixture's states are made under
/// the first process, as the golden edits are, so a later build's
/// process never lands in one.
pub(crate) fn fixed<T>(at: u64, install: &str, f: impl FnOnce() -> T) -> T {
    struct Back;
    impl Drop for Back {
        fn drop(&mut self) {
            CLOCK.set(None);
            INSTALL.set(None);
            IDS.set(None);
            PROCESS.set(None);
        }
    }
    let _back = Back;
    CLOCK.set(Some(at));
    INSTALL.set(Some(install.to_string()));
    IDS.set(Some(1));
    PROCESS.set(Some(1));
    f()
}

/// Whether schema 10 has shipped (0.13.0). Set at the cut, and never
/// back: from then the golden files (`fixtures/*-at-10.*`) are what an
/// earlier build wrote, and their writers refuse. Kept, not deleted,
/// so the next schema's goldens are made the same way.
pub(crate) const SCHEMA_10_CUT: bool = true;

/// Whether schema 11 has shipped (0.14.0). Set at the cut, and never
/// back, as schema 10's was: from then the golden files
/// (`fixtures/*-at-11.*`) are what an earlier build wrote, and their
/// writers refuse. Not set yet: schema 11 is this build's, and its
/// goldens are written by the ignored writer tests with
/// `GREYCARD_WRITE_GOLDEN=1` until the cut.
pub(crate) const SCHEMA_11_CUT: bool = false;

/// The cut is not forgotten: from 0.13.0 on, [`SCHEMA_10_CUT`] is set.
#[test]
fn schema_10_is_cut_by_0_13_0() {
    let mut parts = env!("CARGO_PKG_VERSION")
        .split('.')
        .map(|p| p.parse::<u32>().unwrap_or(0));
    let (major, minor) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    assert!(
        SCHEMA_10_CUT || (major, minor) < (0, 13),
        "0.13.0 ships schema 10: set SCHEMA_10_CUT, so its golden files are never written again"
    );
}

/// The cut is not forgotten either: from 0.14.0 on, [`SCHEMA_11_CUT`]
/// is set.
#[test]
fn schema_11_is_cut_by_0_14_0() {
    let mut parts = env!("CARGO_PKG_VERSION")
        .split('.')
        .map(|p| p.parse::<u32>().unwrap_or(0));
    let (major, minor) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    assert!(
        SCHEMA_11_CUT || (major, minor) < (0, 14),
        "0.14.0 ships schema 11: set SCHEMA_11_CUT, so its golden files are never written again"
    );
}

/// The golden writers' guard: see [`SCHEMA_11_CUT`]. Schema 10's
/// files are cut forever; these writers write schema 11's.
pub(crate) fn may_write_golden() -> bool {
    if SCHEMA_11_CUT {
        panic!(
            "schema 11 is cut: its golden files are an earlier build's and are never written again"
        );
    }
    std::env::var_os("GREYCARD_WRITE_GOLDEN").is_some()
}

/// A fresh folder a test can write into, its own by name and pid.
pub(crate) fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "greycard-edit-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The default edit at an exposure of `stops`.
pub(crate) fn exposed(stops: f32) -> Edit {
    let mut e = Edit::default();
    e.light.exposure = stops;
    e
}
