//! A rating or a label changed on a JPEG or a TIFF, put into the
//! picture's own file as well when Settings asks for it
//! ([`greycard_edit_io::embedded`]).
//!
//! The sidecar is the truth and goes first: a change is noted as its
//! save is made ([`note`]), and handed to one thread once the save is on
//! disk ([`saved`]). A picture of some hundred MB is copied whole there,
//! so the window never waits for one but where the file is about to be
//! moved, deleted, or backed up ([`finish`]), and at the quit. A frame
//! rated again before its file's turn is written once, as it was rated
//! last.
//!
//! A file with a copy on an archive is left alone: its bytes are what
//! pairs it with the copy, and a backup never writes over a picture
//! there. The change is in its sidecar, whose copy follows as before.
//! While a backup runs, every file waits, as which ones it has copied
//! is known once it is done ([`resume`]).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use greycard_edit::Sidecar;
use greycard_edit::meta::Meta;
use greycard_edit_io::embedded::{self, Put};
use greycard_library::{Library, Roots};

use crate::State;
use crate::panel::browser::file_name;

/// The pictures owed a rating and the thread that writes them.
#[derive(Default)]
pub(crate) struct Embeds {
    /// The frames whose rating or label changed in a save not on disk
    /// yet, each with its meta then.
    owed: HashMap<PathBuf, Meta>,
    /// Those whose save is on disk, held for a backup to end.
    held: HashMap<PathBuf, Meta>,
    queue: Arc<Queue>,
}

impl Embeds {
    /// The frame at `was` is at `to` now, and what it is owed with it.
    pub(crate) fn file_moved(&mut self, was: &Path, to: &Path) {
        for kept in [&mut self.owed, &mut self.held] {
            if let Some(meta) = kept.remove(was) {
                kept.insert(to.to_path_buf(), meta);
            }
        }
    }
}

#[derive(Default)]
struct Queue {
    state: Mutex<Waiting>,
    done: Condvar,
    /// Pieces copied, by every write: whether one still moves.
    moved: AtomicUsize,
}

#[derive(Default)]
struct Waiting {
    jobs: VecDeque<Job>,
    /// The thread is there, and takes what is put in.
    running: bool,
    /// The files written since the window last asked.
    written: Vec<PathBuf>,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Job {
    path: PathBuf,
    meta: Meta,
    /// The library's index and roots, to ask for a copy on an archive;
    /// none when no root is one.
    archives: Option<(Option<PathBuf>, Roots)>,
}

/// File `file` is about to be saved: whether the save changes its rating
/// or its label from what was last read or saved, so that its picture is
/// owed the change. Before the save is made, which takes the new ones
/// for what is known.
pub(crate) fn note(st: &mut State, file: usize) {
    let (Some(path), Some(sidecar)) = (st.files.get(file), st.sidecars.get(file)) else {
        return;
    };
    if let Some(meta) = owed_by(st, path, sidecar) {
        let path = path.clone();
        st.work.embeds.owed.insert(path, meta);
    }
}

/// [`note`] of the frame at `path` with the `sidecar` about to be saved,
/// for one no longer listed.
pub(crate) fn note_detached(st: &mut State, path: &Path, sidecar: &Sidecar) {
    if let Some(meta) = owed_by(st, path, sidecar) {
        st.work.embeds.owed.insert(path.to_path_buf(), meta);
    }
}

/// What the picture at `path` is owed by a save of `sidecar`, if anything.
fn owed_by(st: &State, path: &Path, sidecar: &Sidecar) -> Option<Meta> {
    if !st.window.embed_ratings {
        return None;
    }
    let marks = |m: &Meta| (m.rating, m.label);
    let known = sidecar.baseline.as_ref().map(|b| marks(&b.meta));
    // One owed already is owed what the frame has now.
    let owed = st.work.embeds.owed.contains_key(path);
    let changed = owed || known.unwrap_or_default() != marks(&sidecar.meta);
    (changed && embedded::takes_marks(path)).then(|| sidecar.meta.clone())
}

/// The save of the frame at `path` is on disk: its picture's turn, when
/// it is owed one.
pub(crate) fn saved(st: &mut State, path: &Path) {
    let Some(mut meta) = st.work.embeds.owed.remove(path) else {
        return;
    };
    if let Some(f) = st.file_by_path(path) {
        // A join with another writer's save may have said otherwise.
        meta = st.sidecars[f].meta.clone();
    }
    st.work.embeds.held.insert(path.to_path_buf(), meta);
    resume(st);
}

/// The frame at `path` is gone: nothing is owed under that name.
pub(crate) fn forget(st: &mut State, path: &Path) {
    st.work.embeds.owed.remove(path);
    st.work.embeds.held.remove(path);
}

/// Send off what is held, unless a copy to or from an archive runs.
pub(crate) fn resume(st: &mut State) {
    if st.archive.busy() || st.work.embeds.held.is_empty() {
        return;
    }
    let roots = &st.views.library.roots;
    let archives =
        (!roots.archives().is_empty()).then(|| (st.views.index_path.clone(), roots.clone()));
    let queue = Arc::clone(&st.work.embeds.queue);
    let mut state = queue.lock();
    for (path, meta) in st.work.embeds.held.drain() {
        state.jobs.retain(|j| j.path != path);
        state.jobs.push_back(Job {
            path,
            meta,
            archives: archives.clone(),
        });
    }
    if !state.running {
        let theirs = Arc::clone(&queue);
        match std::thread::Builder::new()
            .name("greycard ratings in pictures".into())
            .spawn(move || run(&theirs))
        {
            Ok(_) => state.running = true,
            Err(e) => {
                tracing::warn!("ratings: no thread to write them into the pictures: {e}");
                state.jobs.clear();
            }
        }
    }
    drop(state);
    #[cfg(test)]
    finish(st, None);
}

/// The thread: each file in its turn, until none waits.
fn run(queue: &Queue) {
    loop {
        let job = {
            let mut state = queue.lock();
            let Some(job) = state.jobs.pop_front() else {
                state.running = false;
                queue.done.notify_all();
                break;
            };
            job
        };
        let name = file_name(&job.path);
        let put = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            embedded::put_marks(
                &job.path,
                &job.meta,
                || !on_an_archive(&job),
                || {
                    queue.moved.fetch_add(1, Ordering::Relaxed);
                },
            )
        }))
        .unwrap_or_else(|_| Err(std::io::Error::other("the write panicked")));
        queue.moved.fetch_add(1, Ordering::Relaxed);
        match put {
            Ok(Put::Same) => {}
            Ok(Put::Held) => tracing::info!(
                "{name}: it has a copy on an archive, so its rating is in the sidecar alone"
            ),
            Ok(Put::Written) => {
                tracing::debug!("{name}: its rating and label written into it");
                queue.lock().written.push(job.path);
            }
            Err(e) => tracing::warn!("{name}: its rating not written into it: {e}"),
        }
    }
    #[cfg(not(test))]
    {
        let _ = slint::invoke_from_event_loop(|| {
            if let Some(state) = crate::STATE.with(|s| s.borrow().clone()) {
                land(&mut state.borrow_mut());
            }
        });
    }
}

/// Whether the job's file has a copy on an archive. One the index cannot
/// say of has: the file is left alone.
fn on_an_archive(job: &Job) -> bool {
    let Some((index, roots)) = &job.archives else {
        return false;
    };
    let asked = || -> Result<bool, Box<dyn std::error::Error>> {
        let index = index.as_ref().ok_or("the library's index is not open")?;
        let lib = Library::open_read_only(index)?;
        lib.set_busy_timeout(Duration::from_secs(5))?;
        // As the file is now, which its row may not be yet.
        let hash = greycard_library::hash::hash_file(&job.path)?;
        Ok(greycard_library::sync_note::on_an_archive(
            &lib, roots, &job.path, &hash,
        )?)
    };
    asked().unwrap_or_else(|e| {
        tracing::warn!(
            "{}: whether it has a copy on an archive is not known: {e}",
            file_name(&job.path)
        );
        true
    })
}

/// The rows of the files written brought up to date: each has a new
/// content hash, which its collections and stacks follow from there.
fn land(st: &mut State) {
    let written: HashSet<PathBuf> = {
        let mut state = st.work.embeds.queue.lock();
        std::mem::take(&mut state.written).into_iter().collect()
    };
    if let Some(indexer) = &st.views.index {
        for path in written {
            indexer.file(path);
        }
    }
}

/// Wait for the files being written: before one is moved, deleted, or
/// copied to an archive, and at the quit. With `stall`, given up once
/// nothing has moved for that long, those not begun let go: their rating
/// is in the sidecar, and one cut off leaves the old file whole.
pub(crate) fn finish(st: &mut State, stall: Option<Duration>) {
    let queue = Arc::clone(&st.work.embeds.queue);
    let mut state = queue.lock();
    let (mut seen, mut since) = (queue.moved.load(Ordering::Relaxed), Instant::now());
    while state.running {
        state = queue
            .done
            .wait_timeout(state, Duration::from_millis(50))
            .unwrap_or_else(PoisonError::into_inner)
            .0;
        let now = queue.moved.load(Ordering::Relaxed);
        if now != seen {
            (seen, since) = (now, Instant::now());
        }
        if stall.is_some_and(|s| since.elapsed() >= s) && state.running {
            tracing::warn!(
                "ratings: a picture's file does not answer; {} more left with their rating in \
                 the sidecar alone",
                state.jobs.len()
            );
            state.jobs.clear();
            break;
        }
    }
    drop(state);
    land(st);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{state_for, window};
    use greycard_edit::meta::Label;
    use greycard_edit_io::on_disk::inside_read;
    use greycard_library::fixture::write_jpeg_with_packet;

    fn scratch(what: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "greycard-embed-{what}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dunce::canonicalize(&dir).unwrap()
    }

    /// The cells the tests' windows show.
    const FILES: usize = 2;

    fn stars(path: &Path) -> Option<u8> {
        inside_read(path).unwrap().stars
    }

    fn rated(path: &Path) -> u8 {
        let start = greycard_edit::Edit::for_picture();
        Sidecar::load(path, &start).unwrap().unwrap().meta.rating
    }

    fn rate(st: &mut State, file: usize, stars: u8) {
        st.sidecars[file].meta.set_rating(stars);
        crate::sidecars::write_file(st, file);
    }

    /// With the setting on, a rating and a label given to a JPEG are in
    /// its file as well as its sidecar, by a save of one frame and of a
    /// batch; with it off, the file is left byte for byte.
    #[test]
    fn a_rating_is_written_into_the_jpeg_when_asked_for() {
        let dir = scratch("asked");
        let files: Vec<PathBuf> = ["a.jpg", "b.jpg"].iter().map(|n| dir.join(n)).collect();
        for f in &files {
            write_jpeg_with_packet(f, None);
        }
        let before = std::fs::read(&files[0]).unwrap();
        let app = window(FILES);
        let (state, _worker) = state_for(&app, files.clone());
        let mut st = state.borrow_mut();
        st.window.write_sidecars = true;
        rate(&mut st, 0, 4);
        assert_eq!(std::fs::read(&files[0]).unwrap(), before, "off by default");

        st.window.embed_ratings = true;
        rate(&mut st, 0, 3);
        assert_eq!(stars(&files[0]), Some(3));
        assert_eq!(rated(&files[0]), 3);
        st.sidecars[0].meta.label = Label::Red;
        st.sidecars[1].meta.set_rating(5);
        crate::sidecars::write_files(&mut st, &[0, 1]);
        crate::panel::saves::finish(&mut st, None);
        let inside = inside_read(&files[0]).unwrap();
        assert_eq!((inside.stars, inside.words.label), (Some(3), Label::Red));
        assert_eq!(stars(&files[1]), Some(5));
        rate(&mut st, 0, 0);
        assert_eq!(stars(&files[0]), None);
        drop(st);
        crate::testing::remove_dir_retry(&dir);
    }

    /// A save that changes neither leaves the file alone, though the two
    /// say otherwise: the stars another program gave the file since are
    /// not taken out of it by a title set here.
    #[test]
    fn a_save_of_something_else_leaves_the_file() {
        let dir = scratch("else");
        let file = dir.join("a.jpg");
        let theirs = greycard_library::fixture::words_packet("", "", &[], 4, "");
        write_jpeg_with_packet(&file, Some(&theirs));
        let before = std::fs::read(&file).unwrap();
        let app = window(FILES);
        let (state, _worker) = state_for(&app, vec![file.clone()]);
        let mut st = state.borrow_mut();
        st.window.write_sidecars = true;
        st.window.embed_ratings = true;
        st.sidecars[0].meta.set_title("Low tide");
        crate::sidecars::write_file(&mut st, 0);
        assert_eq!(std::fs::read(&file).unwrap(), before);
        drop(st);
        crate::testing::remove_dir_retry(&dir);
    }

    /// A rating held while its frame is moved or deleted is in the file
    /// too once it is saved, though another folder be open by then.
    #[test]
    fn a_rating_saved_after_its_folder_was_left_is_in_the_file() {
        use crate::panel::move_frames::{flush_detached_save, snapshot};
        let dir = scratch("detached");
        let files = [dir.join("a.jpg"), dir.join("b.jpg")];
        for f in &files {
            write_jpeg_with_packet(f, None);
        }
        let app = window(FILES);
        let (state, _worker) = state_for(&app, vec![files[0].clone()]);
        let mut st = state.borrow_mut();
        st.window.write_sidecars = true;
        st.window.embed_ratings = true;
        st.sidecars[0].meta.set_rating(4);
        let held = snapshot(&mut st, 0).unwrap();
        st.files[0] = files[1].clone();
        st.sidecars[0] = Sidecar::default();
        flush_detached_save(&mut st, &files[0], held);
        assert_eq!((rated(&files[0]), stars(&files[0])), (4, Some(4)));
        assert_eq!(stars(&files[1]), None);
        drop(st);
        crate::testing::remove_dir_retry(&dir);
    }

    /// A file with a copy on an archive keeps its bytes, so the two stay
    /// paired, and its rating is in the sidecar; one beside it with no
    /// copy is written. With no index to ask, neither would be.
    #[test]
    fn a_file_with_a_copy_on_an_archive_is_left_alone() {
        let dir = scratch("archive");
        let (local, nas) = (dir.join("local"), dir.join("nas"));
        let files = [local.join("a.jpg"), local.join("b.jpg")];
        for (i, f) in files.iter().enumerate() {
            let words = greycard_library::fixture::words_packet(&format!("{i}"), "", &[], 0, "");
            write_jpeg_with_packet(f, Some(&words));
        }
        std::fs::create_dir_all(&nas).unwrap();
        std::fs::copy(&files[0], nas.join("a.jpg")).unwrap();
        let before = std::fs::read(&files[0]).unwrap();
        let db = dir.join("library.sqlite");
        {
            let mut lib = Library::open(&db).unwrap();
            for d in [&local, &nas] {
                lib.index_folder(d, &mut |_| ()).unwrap();
            }
        }
        let app = window(FILES);
        let (state, _worker) = state_for(&app, files.to_vec());
        let mut st = state.borrow_mut();
        st.window.write_sidecars = true;
        st.window.embed_ratings = true;
        let mut roots = Roots::default();
        roots.add(&local).unwrap();
        roots.add(&nas).unwrap();
        roots.set_archive(&nas, true);
        st.views.library.roots = roots;
        rate(&mut st, 1, 2);
        assert_eq!(stars(&files[1]), None, "the index not open");
        st.views.index_path = Some(db);
        rate(&mut st, 0, 4);
        rate(&mut st, 1, 4);
        assert_eq!(std::fs::read(&files[0]).unwrap(), before);
        assert_eq!(rated(&files[0]), 4);
        assert_eq!(stars(&files[1]), Some(4));
        drop(st);
        crate::testing::remove_dir_retry(&dir);
    }
}
