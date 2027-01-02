//! A rating or a label changed on a JPEG or a TIFF, put into the
//! picture's own file as well when Settings asks for it
//! ([`greycard_edit_io::embedded`]).
//!
//! The sidecar is the truth and goes first: a change is noted as its
//! save is made ([`note`]), and handed to one thread once the save is on
//! disk ([`saved`]). A picture of some hundred MB is copied whole there,
//! so the window waits for one only before a backup and at the quit,
//! while it moves ([`finish`]). A frame about to be moved or deleted is
//! taken out of the queue, its write stopped if it was under way
//! ([`hold`]), and goes once the move or the delete is done, from where
//! it is then. A frame rated again before its file's turn is written
//! once, as it was rated last.
//!
//! A file with a copy on an archive is left alone: its bytes are what
//! pairs it with the copy, and a backup never writes over a picture
//! there. The change is in its sidecar, whose copy follows as before.
//! While a backup runs, every file waits, as which ones it has copied
//! is known once it is done ([`resume`]).

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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
    /// Those whose save is on disk, held for a backup, or the move or
    /// the delete they are in, to end.
    held: HashMap<PathBuf, Meta>,
    queue: Arc<Queue>,
    /// A test's own: the queue is left to its thread, not waited for as
    /// it is filled.
    #[cfg(test)]
    unwaited: bool,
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

    /// Jobs not begun, and the write under way, stopped: held again. A
    /// file rated since keeps its last rating: what is held already is
    /// the newest, and what waits is newer than what is being written.
    fn hold_back(&mut self, waiting: VecDeque<Job>, now: Option<&Writing>) {
        for job in waiting {
            self.held.entry(job.path).or_insert(job.meta);
        }
        if let Some((path, meta, stop)) = now {
            stop.store(true, Ordering::Relaxed);
            let _ = (self.held.entry(path.clone())).or_insert_with(|| meta.clone());
        }
    }
}

/// The file being written, what goes into it, and the word that ends
/// the write.
type Writing = (PathBuf, Meta, Arc<AtomicBool>);

#[derive(Default)]
struct Queue {
    state: Mutex<Waiting>,
    done: Condvar,
    /// Pieces copied, by every write: whether one still moves.
    moved: AtomicUsize,
    /// A test's hold on the thread, before each write.
    #[cfg(test)]
    gate: Mutex<()>,
}

#[derive(Default)]
struct Waiting {
    jobs: VecDeque<Job>,
    now: Option<Writing>,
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

/// The most a move or a delete waits for the write of a file of its own
/// to stop.
const STOP_WAIT: Duration = crate::sidecars::LEAVE_WRITE_WAIT;

/// Pictures told by folder and by name without the extension, as a
/// move or a delete takes the JPEG beside its raw.
struct Touched<'a>(HashSet<(&'a Path, &'a OsStr)>);

impl<'a> Touched<'a> {
    fn key(path: &Path) -> Option<(&Path, &OsStr)> {
        Some((path.parent()?, path.file_stem()?))
    }

    fn of(frames: impl IntoIterator<Item = &'a PathBuf>) -> Self {
        Self(frames.into_iter().filter_map(|f| Self::key(f)).collect())
    }

    fn has(&self, path: &Path) -> bool {
        Self::key(path).is_some_and(|k| self.0.contains(&k))
    }
}

/// `frames` are about to be moved or deleted: those waiting are taken
/// out of the queue and held, and the write of one is stopped and waited
/// for, [`STOP_WAIT`] at the most. The other files go on. A write that
/// does not answer by then ends without taking its file's name, whenever
/// it does.
pub(crate) fn hold(st: &mut State, frames: &[PathBuf]) {
    let touched = Touched::of(frames);
    let queue = Arc::clone(&st.work.embeds.queue);
    let mut state = queue.lock();
    let (theirs, others): (VecDeque<Job>, VecDeque<Job>) =
        (state.jobs.drain(..)).partition(|j| touched.has(&j.path));
    state.jobs = others;
    let since = Instant::now();
    let now = state.now.as_ref().filter(|(path, ..)| touched.has(path));
    st.work.embeds.hold_back(theirs, now);
    while state.now.as_ref().is_some_and(|(p, ..)| touched.has(p)) {
        let left = STOP_WAIT.saturating_sub(since.elapsed());
        if left.is_zero() {
            tracing::warn!("ratings: a picture's file does not answer; not waited for");
            break;
        }
        state = (queue.done.wait_timeout(state, left))
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
    drop(state);
    land(st);
}

/// The frame at `was` is at `to` after a move, and what it is owed with
/// it: before [`resume`].
pub(crate) fn moved(st: &mut State, was: &Path, to: &Path) {
    st.work.embeds.file_moved(was, to);
}

/// Send off what is held, unless a copy to or from an archive runs; and
/// but for what a move or a delete under way has in hand.
pub(crate) fn resume(st: &mut State) {
    if st.archive.busy() || st.work.embeds.held.is_empty() {
        return;
    }
    let roots = &st.views.library.roots;
    let archives =
        (!roots.archives().is_empty()).then(|| (st.views.index_path.clone(), roots.clone()));
    let in_hand = Touched::of(
        (st.sheets.moving.iter().flat_map(|m| &m.planned))
            .chain(st.sheets.deleting.iter().flat_map(|d| &d.planned)),
    );
    let free: Vec<(PathBuf, Meta)> = (st.work.embeds.held)
        .extract_if(|path, _| !in_hand.has(path))
        .collect();
    if free.is_empty() {
        return;
    }
    let queue = Arc::clone(&st.work.embeds.queue);
    let mut state = queue.lock();
    for (path, meta) in free {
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
    if !st.work.embeds.unwaited {
        finish(st, None);
    }
}

/// The thread: each file in its turn, until none waits.
fn run(queue: &Queue) {
    loop {
        let (job, stop) = {
            let mut state = queue.lock();
            state.now = None;
            queue.done.notify_all();
            let Some(job) = state.jobs.pop_front() else {
                state.running = false;
                break;
            };
            let stop = Arc::new(AtomicBool::new(false));
            state.now = Some((job.path.clone(), job.meta.clone(), Arc::clone(&stop)));
            (job, stop)
        };
        #[cfg(test)]
        drop(queue.gate.lock());
        let go_on = || !stop.load(Ordering::Relaxed);
        let name = file_name(&job.path);
        let put = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            embedded::put_marks(
                &job.path,
                &job.meta,
                || go_on() && !on_an_archive(&job) && go_on(),
                || {
                    queue.moved.fetch_add(1, Ordering::Relaxed);
                    go_on()
                },
            )
        }))
        .unwrap_or_else(|_| Err(std::io::Error::other("the write panicked")));
        queue.moved.fetch_add(1, Ordering::Relaxed);
        match put {
            Ok(Put::Same) => {}
            Ok(Put::Held | Put::Stopped) if !go_on() => {
                tracing::debug!("{name}: its rating waits, the file being in use");
            }
            Ok(Put::Stopped) => {}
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

/// Wait for the files being written: before a copy to an archive, and at
/// the quit. With `stall`, given up once nothing has moved for that
/// long: the one being written is stopped, and it and those not begun are
/// held, to go when the copy is done. At the quit they go no more: their
/// rating is in the sidecar, and one cut off leaves the old file whole.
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
                "ratings: a picture's file does not answer; {} more wait with it, their rating \
                 in the sidecar",
                state.jobs.len()
            );
            let waiting = std::mem::take(&mut state.jobs);
            st.work.embeds.hold_back(waiting, state.now.as_ref());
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

    type Unwaited = (
        crate::App,
        std::rc::Rc<crate::Shared>,
        std::rc::Rc<crate::Worker>,
        Vec<PathBuf>,
    );

    /// A window over JPEGs of `names`, the queue left to its thread.
    fn unwaited(dir: &Path, names: &[&str]) -> Unwaited {
        let files: Vec<PathBuf> = names.iter().map(|n| dir.join(n)).collect();
        for f in &files {
            write_jpeg_with_packet(f, None);
        }
        let app = window(files.len());
        let (state, worker) = state_for(&app, files.clone());
        {
            let mut st = state.borrow_mut();
            st.window.write_sidecars = true;
            st.window.embed_ratings = true;
            st.work.embeds.unwaited = true;
        }
        (app, state, worker, files)
    }

    /// Until the thread has taken up a file.
    fn taken_up(queue: &Queue) {
        let since = Instant::now();
        while queue.lock().now.is_none() {
            assert!(
                since.elapsed() < Duration::from_secs(20),
                "nothing taken up"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// A frame about to be moved is taken out of the queue at once,
    /// whatever is written before it; one whose own write does not
    /// answer is waited for no longer than the limit, and the write
    /// never lands under the old name. Neither goes while the move has
    /// it, and both go into the files where they are after it. The rest
    /// of the queue goes on.
    #[test]
    fn a_move_waits_for_its_own_files_alone() {
        let dir = scratch("hold");
        let (_app, state, _worker, files) = unwaited(&dir, &["a.jpg", "b.jpg", "c.jpg"]);
        let mut st = state.borrow_mut();
        let queue = Arc::clone(&st.work.embeds.queue);
        let gate = queue.gate.lock().unwrap();
        for (i, stars) in [(0, 3), (1, 4), (2, 5)] {
            rate(&mut st, i, stars);
        }
        taken_up(&queue);

        let since = Instant::now();
        hold(&mut st, &files[1..2]);
        assert!(
            since.elapsed() < STOP_WAIT,
            "another's write not waited for"
        );
        hold(&mut st, &files[..1]);
        assert!(since.elapsed() >= STOP_WAIT);
        assert_eq!(st.work.embeds.held.len(), 2);
        drop(gate);
        finish(&mut st, None);
        assert_eq!(
            files.iter().map(|f| stars(f)).collect::<Vec<_>>(),
            [None, None, Some(5)]
        );

        // Moved, and a save of another frame lands meanwhile.
        let to = dir.join("moved.jpg");
        greycard_core::testing::rename_retry(&files[1], &to);
        moved(&mut st, &files[1], &to);
        resume(&mut st);
        finish(&mut st, None);
        assert_eq!((stars(&files[0]), stars(&to)), (Some(3), Some(4)));
        assert!(!files[1].exists());
        drop(st);
        crate::testing::remove_dir_retry(&dir);
    }

    /// A write already copying stops for a delete of its file.
    #[test]
    fn a_write_under_way_stops_for_its_file() {
        let dir = scratch("stop");
        let (_app, state, _worker, files) = unwaited(&dir, &["a.jpg"]);
        let mut st = state.borrow_mut();
        let queue = Arc::clone(&st.work.embeds.queue);
        let (up, is_up) = std::sync::mpsc::channel();
        let answers = std::thread::scope(|s| {
            s.spawn(|| {
                // The write let go on once it has been told to stop.
                let gate = queue.gate.lock().unwrap();
                up.send(()).unwrap();
                let told = |q: &Waiting| {
                    (q.now.as_ref()).is_some_and(|(.., stop)| stop.load(Ordering::Relaxed))
                };
                let since = Instant::now();
                while !told(&queue.lock()) && since.elapsed() < Duration::from_secs(20) {
                    std::thread::sleep(Duration::from_millis(2));
                }
                drop(gate);
            });
            is_up.recv().unwrap();
            rate(&mut st, 0, 3);
            taken_up(&queue);
            let since = Instant::now();
            hold(&mut st, &files);
            since.elapsed()
        });
        assert!(answers < STOP_WAIT, "{answers:?}");
        assert_eq!(stars(&files[0]), None);
        forget(&mut st, &files[0]);
        resume(&mut st);
        finish(&mut st, None);
        assert_eq!(stars(&files[0]), None, "a deleted frame is owed nothing");
        drop(st);
        crate::testing::remove_dir_retry(&dir);
    }

    /// While a move has a frame in hand, a rating of another sends that
    /// one alone; the camera's JPEG beside a raw counts as the raw's.
    #[test]
    fn what_a_move_has_in_hand_is_told_by_its_name() {
        let frames = [PathBuf::from("/p/a.CR3"), PathBuf::from("/p/b.jpg")];
        let touched = Touched::of(&frames);
        for (path, has) in [
            ("/p/a.jpg", true),
            ("/p/b.jpg", true),
            ("/p/c.jpg", false),
            ("/q/a.jpg", false),
            ("/p/a-1.jpg", false),
        ] {
            assert_eq!(touched.has(Path::new(path)), has, "{path}");
        }
    }

    /// A drive that stalls as a backup begins: the wait ends, no rating
    /// is let go of, and all are in their files once it is done.
    #[test]
    fn a_stall_holds_the_ratings_for_later() {
        let dir = scratch("stall");
        let (_app, state, _worker, files) = unwaited(&dir, &["a.jpg", "b.jpg", "c.jpg"]);
        let mut st = state.borrow_mut();
        let queue = Arc::clone(&st.work.embeds.queue);
        let gate = queue.gate.lock().unwrap();
        for (i, stars) in [(0, 3), (1, 4), (2, 5)] {
            rate(&mut st, i, stars);
        }
        taken_up(&queue);
        finish(&mut st, Some(Duration::from_millis(100)));
        assert_eq!(st.work.embeds.held.len(), 3);
        drop(gate);
        finish(&mut st, None);
        assert!(files.iter().all(|f| stars(f).is_none()), "held");
        resume(&mut st);
        finish(&mut st, None);
        assert_eq!(
            files.iter().map(|f| stars(f)).collect::<Vec<_>>(),
            [Some(3), Some(4), Some(5)]
        );
        drop(st);
        crate::testing::remove_dir_retry(&dir);
    }

    /// Move rejects goes ahead with ratings waiting, and each is in its
    /// file where the move put it, and in one that stayed.
    #[test]
    fn the_rejects_take_their_ratings_with_them() {
        let dir = scratch("rejects");
        let (app, state, worker, files) = unwaited(&dir, &["a.jpg", "b.jpg", "c.jpg"]);
        let mut st = state.borrow_mut();
        let queue = Arc::clone(&st.work.embeds.queue);
        let gate = queue.gate.lock().unwrap();
        for (i, stars) in [(0, 3), (1, 4), (2, 5)] {
            if i > 0 {
                st.sidecars[i].meta.flag = greycard_edit::meta::Flag::Reject;
            }
            rate(&mut st, i, stars);
        }
        taken_up(&queue);
        let since = Instant::now();
        crate::panel::cull::move_rejects(&mut st, &app, &worker);
        assert!(since.elapsed() < STOP_WAIT, "a's write not waited for");
        assert_eq!(st.files, files[..1]);
        drop(gate);
        finish(&mut st, None);
        let out = |name: &str| dir.join("rejects").join(name);
        assert_eq!(
            [&files[0], &out("b.jpg"), &out("c.jpg")].map(|f| stars(f)),
            [Some(3), Some(4), Some(5)]
        );
        assert!(!files[1].exists() && !files[2].exists());
        assert!(st.work.embeds.held.is_empty());
        drop(st);
        crate::testing::remove_dir_retry(&dir);
    }

    /// A move on its own thread the same, a rating of another frame
    /// given meanwhile sending off no more than that one.
    #[test]
    fn a_move_takes_its_ratings_with_it() {
        use crate::panel::move_frames::{start_move, tests::land_all};
        let dir = scratch("moves");
        let dest = dir.join("dest");
        std::fs::create_dir_all(&dest).unwrap();
        let (app, state, worker, files) = unwaited(&dir, &["a.jpg", "b.jpg", "c.jpg"]);
        let mut st = state.borrow_mut();
        let queue = Arc::clone(&st.work.embeds.queue);
        let gate = queue.gate.lock().unwrap();
        for (i, stars) in [(0, 3), (1, 4)] {
            rate(&mut st, i, stars);
        }
        taken_up(&queue);
        start_move(&mut st, &app, &worker, vec![files[1].clone()], dest.clone());
        rate(&mut st, 2, 5);
        let held: Vec<_> = st.work.embeds.held.keys().cloned().collect();
        assert_eq!(held, files[1..2]);
        land_all(&mut st, &app, &worker);
        assert!(st.work.embeds.held.is_empty());
        drop(gate);
        finish(&mut st, None);
        assert_eq!(
            [&files[0], &dest.join("b.jpg"), &files[2]].map(|f| stars(f)),
            [Some(3), Some(4), Some(5)]
        );
        assert!(!files[1].exists());
        drop(st);
        crate::testing::remove_dir_retry(&dir);
    }

    /// A frame rated again while its first rating is being written keeps
    /// the last through a stall, however often.
    #[test]
    fn the_last_rating_is_the_one_held() {
        let dir = scratch("last");
        let (_app, state, _worker, files) = unwaited(&dir, &["a.jpg"]);
        let mut st = state.borrow_mut();
        let queue = Arc::clone(&st.work.embeds.queue);
        let gate = queue.gate.lock().unwrap();
        rate(&mut st, 0, 3);
        taken_up(&queue);
        rate(&mut st, 0, 4);
        let stall = Some(Duration::from_millis(50));
        finish(&mut st, stall);
        assert_eq!(st.work.embeds.held[&files[0]].rating, 4);
        // Again, the first write still there and a newer one held.
        st.work.embeds.held.get_mut(&files[0]).unwrap().rating = 5;
        finish(&mut st, stall);
        assert_eq!(st.work.embeds.held[&files[0]].rating, 5);
        resume(&mut st);
        drop(gate);
        finish(&mut st, None);
        assert_eq!(stars(&files[0]), Some(5));
        drop(st);
        crate::testing::remove_dir_retry(&dir);
    }
}
