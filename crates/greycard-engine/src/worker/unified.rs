//! The worker's side of the remove on unified memory
//! ([`crate::ai::give_back_unified`]): what is free beside the editor
//! for a round of the window's fills, the shelf lent to the open
//! frame's models for it, and the give-back at a round's end and on
//! leaving the frame. Off unified memory none of it reads anything: the
//! card's give-back ([`crate::ai::give_back_card`]) is the one there.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::base::FrameKept;
use super::shelf::Shelf;
use super::{Ai, Queue};

/// [`crate::ai::give_back_unified`] over the worker's models at
/// `moment`, as the card's give-back asks [`crate::ai::give_back_card`].
pub(super) fn give_back_after_fills(
    ai: &mut Ai,
    others: [&mut Option<Ai>; 3],
    beside: Option<crate::memory::Beside>,
    moment: crate::ai::Moment,
    lock: &Mutex<Queue>,
) -> bool {
    let mut all: Vec<&mut Ai> = vec![ai];
    all.extend(others.into_iter().filter_map(Option::as_mut));
    let gave = crate::ai::give_back_unified(&mut all, beside, moment);
    #[cfg(test)]
    if gave {
        let mut q = lock.lock().expect("worker queue");
        let begun = q.ran_at_by_test.len();
        q.unified_gave_by_test.push(begun);
    }
    #[cfg(not(test))]
    let _ = lock;
    gave
}

/// What lets the oldest bases of the shelf `lent` go for so many bytes,
/// never the open frame's (`open`), for the open frame's models
/// ([`crate::ai::Ai::set_shelf_let_go`]).
pub(super) fn shelf_let_go(
    lent: &Arc<Mutex<Option<Shelf>>>,
    open: Option<PathBuf>,
) -> crate::ai::ShelfLetGo {
    let lent = lent.clone();
    Box::new(move |bytes| {
        lent.lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
            .map_or((0, 0), |s| s.let_go_oldest(bytes, open.as_deref()))
    })
}

/// The shelf lent for a round of fills, back.
pub(super) fn take_lent(lent: &Arc<Mutex<Option<Shelf>>>) -> Option<Shelf> {
    lent.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// The machine's memory where its GPU shares it, as the remove reads
/// the adapter (`webgpu_unified`, once the adapter has been asked for);
/// none elsewhere or where the system will not say. `by_test` is a test's
/// unified machine's bytes; a test build's worker (the testing feature's
/// too) is never on unified memory otherwise, whatever the machine
/// running it, a Mac's included.
pub(super) fn unified_ram(by_test: Option<u64>) -> Option<u64> {
    match by_test {
        Some(ram) => Some(ram),
        None if !cfg!(any(test, feature = "testing"))
            && greycard_ai::runtime::webgpu_unified_if_probed() == Some(true) =>
        {
            greycard_ai::ram::physical()
        }
        None => None,
    }
}

/// The machine's memory for a round of fills, whatever its GPU: the
/// remove itself, once loaded, says whether it is unified and so
/// whether the room is read ([`crate::ai::Ai::set_fill_room`]). A test
/// build's only as a test has it.
pub(super) fn fill_ram(by_test: Option<u64>) -> Option<u64> {
    by_test.or_else(|| {
        if cfg!(any(test, feature = "testing")) {
            None
        } else {
            greycard_ai::ram::physical()
        }
    })
}

/// What the system could give now without swapping
/// ([`greycard_ai::ram::available`]), or a test's figure; a test build
/// reads no system's.
pub(super) fn available_now(by_test: Option<u64>) -> Option<u64> {
    by_test.or_else(|| {
        if cfg!(any(test, feature = "testing")) {
            None
        } else {
            greycard_ai::ram::available()
        }
    })
}

/// What is free beside the editor on a machine of `ram` bytes
/// ([`crate::memory::Beside`]): beside the open frame `base`, under the
/// edit of its last develop, and the shelf's bases, those of the open
/// file at `open` kept from what may be let go. None without the memory
/// or a frame open.
pub(super) fn beside_of(
    ram: Option<u64>,
    open: Option<&Path>,
    base: Option<&FrameKept>,
    shelf: Option<&Shelf>,
    gpu: Option<&greycard_gpu::Context>,
) -> Option<crate::memory::Beside> {
    let ram = ram?;
    let b = base?;
    let edit = b.developed_as.as_ref().map_or(&b.edit, |(e, _)| e);
    Some(crate::memory::Beside::of(
        ram,
        crate::memory::pixels(&b.facts),
        super::shelf::Gpu::of(gpu),
        super::shelf::Uses::of(edit),
        shelf.map_or(0, Shelf::bytes),
        shelf.map_or(0, |s| s.bytes_but(open)),
    ))
}

/// [`beside_of`] on unified memory alone ([`unified_ram`]).
pub(super) fn unified_beside(
    by_test: Option<u64>,
    open: Option<&Path>,
    base: Option<&FrameKept>,
    shelf: Option<&Shelf>,
    gpu: Option<&greycard_gpu::Context>,
) -> Option<crate::memory::Beside> {
    beside_of(unified_ram(by_test), open, base, shelf, gpu)
}
