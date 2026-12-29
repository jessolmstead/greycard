//! What a panorama's blend is reckoned to want (`merge::pano::wants`)
//! against what it holds, counted by the allocator from the frames'
//! placing to the file: made-up frames turned about the lens, laid on a
//! cylinder. The reckoning refuses a panorama the machine has not the
//! memory for, so it may not be under what is held, nor far over it. A
//! binary of its own, since the count is the whole process's.

use std::alloc::{GlobalAlloc, Layout, System};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use greycard_core::merge::Noise;
use greycard_core::merge::testing::{mosaic_of, turned, write_dng_shot};
use greycard_edit::Edit;
use greycard_engine::merge::Step;
use greycard_engine::merge::pano::{Options, pano};
use greycard_engine::walk::NoModels;

/// Every byte the process has live, and the most it has had since the
/// mark was last reset.
struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grown(by: usize) {
    let now = LIVE.fetch_add(by, Ordering::SeqCst) + by;
    PEAK.fetch_max(now, Ordering::SeqCst);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract, passed on.
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            grown(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's contract, passed on.
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            grown(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract, passed on.
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::SeqCst);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller's contract, passed on.
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            if new_size >= layout.size() {
                grown(new_size - layout.size());
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::SeqCst);
            }
        }
        p
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

const W: usize = 960;
const H: usize = 640;
/// 30 mm on a full-frame sensor 960 pixels wide.
const FOCAL: f64 = 800.0;

fn lenses() -> Arc<greycard_lens::Database> {
    let mut db = greycard_lens::Database::default();
    db.read_xml(
        "<lensdatabase version=\"2\"><camera><maker>Synthetic</maker><model>Pano</model>\
         <mount>None</mount><cropfactor>1</cropfactor></camera></lensdatabase>",
    )
    .unwrap();
    Arc::new(db)
}

/// The bytes `n` frames `step` radians apart are reckoned to want, and
/// the most held over what was when they were placed.
fn merged(n: usize, step: f64) -> (u64, u64) {
    let dir: PathBuf =
        std::env::temp_dir().join(format!("greycard-pano-memory-{n}-{}", std::process::id()));
    greycard_core::testing::remove_dir_retry(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let files: Vec<PathBuf> = (0..n)
        .map(|k| {
            let path = dir.join(format!("IMG_{k}.dng"));
            let yaw = (k as f64 - (n - 1) as f64 / 2.0) * step;
            let samples = mosaic_of(W, H, 1.0, Noise::ASSUMED, 40 + k as u64, |x, y, c| {
                turned(x, y, c, W, H, FOCAL, yaw)
            });
            write_dng_shot(&path, samples, (W, H), (1, 100), 100, "Pano", Some(30));
            path
        })
        .collect();
    let before = AtomicUsize::new(0);
    let report = pano(
        &files,
        &Edit::default(),
        &Options {
            lenses: Some(lenses()),
            ..Options::default()
        },
        &mut NoModels,
        &|s: Step| {
            if s == Step::Placing {
                let live = LIVE.load(Ordering::SeqCst);
                before.store(live, Ordering::SeqCst);
                PEAK.store(live, Ordering::SeqCst);
            }
        },
    )
    .unwrap();
    let held = PEAK.load(Ordering::SeqCst) - before.load(Ordering::SeqCst);
    greycard_core::testing::remove_dir_retry(&dir);
    (report.wants_bytes, held as u64)
}

/// Few frames and many, a little overlap and nearly all of it: what is
/// held is within what was reckoned, and more than two thirds of it.
#[test]
fn a_blend_holds_what_it_is_reckoned_to() {
    for (n, step) in [(2, 0.45), (7, 0.45), (5, 0.12)] {
        let (wants, held) = merged(n, step);
        println!(
            "{n} frames {step} apart: reckoned {:.1} MB, held {:.1} MB",
            wants as f64 / 1e6,
            held as f64 / 1e6
        );
        assert!(
            held <= wants,
            "{n} at {step}: {held} held, {wants} reckoned"
        );
        assert!(
            3 * held > 2 * wants,
            "{n} at {step}: {held} held, {wants} reckoned"
        );
    }
}
