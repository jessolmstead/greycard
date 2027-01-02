//! Raw brightness, in Settings under Editing: where a body's raws open,
//! learned from the user's own raws and the DNGs Adobe DNG Converter made
//! of them (`greycard_edit_io::learn`), in the library, the open folder,
//! or a folder the user chooses.
//!
//! Learn reads the pairs there on a thread and keeps what they teach
//! in the user's file (`greycard_edit::learned::store_path`); Clear
//! empties it. Either way the frames held follow at once
//! ([`starts_again`]): one nobody has developed starts where its body's
//! raws open now, the one on screen included, and an edit already made
//! keeps its brightness. A run goes on with Settings closed, as a job.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use greycard_edit::learned::{self, Learned};
use greycard_edit_io::learn::{self, Lesson, Refused, Step};
use slint::{ComponentHandle, ModelRc, VecModel};

use crate::jobs::Kind;
use crate::panel::camera_match::{folder_of, library_of, strings};
use crate::{App, LearnedCamera, STATE, Shared, State, tr};

/// How often a count is passed on to the window.
const TICK: std::time::Duration = std::time::Duration::from_millis(100);

/// Where Learn looks for raws and their DNGs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Library,
    /// The open frame's folder.
    Open,
    /// The one the user chose ([`Learning::folder`]).
    Chosen,
    /// The list's last row, which asks for a folder.
    Choose,
}

/// The section's state between its callbacks.
#[derive(Default)]
pub(crate) struct Learning {
    /// Where to look, as last picked; none is the first there is.
    place: Option<Place>,
    /// The folder chosen, listed from then on.
    folder: Option<PathBuf>,
    /// The run under way, to stop it.
    cancel: Option<Arc<AtomicBool>>,
    /// Counts the times the frames held were asked to follow, so an
    /// answer behind a later one is dropped.
    asked: u64,
    /// The file a test keeps the numbers in, for the user's.
    #[cfg(test)]
    store: Option<PathBuf>,
}

impl Learning {
    /// Whether no run is under way.
    pub(crate) fn idle(&self) -> bool {
        self.cancel.is_none()
    }

    fn store(&self) -> Option<PathBuf> {
        #[cfg(test)]
        return self.store.clone();
        #[cfg(not(test))]
        learned::store_path()
    }
}

/// What a run's thread says to the window.
enum Message {
    /// Pairs read or compared, of how many.
    Count {
        comparing: bool,
        done: usize,
        of: usize,
    },
    Finished(Ended),
}

/// How a run ended.
struct Ended {
    /// The words to leave in the section, a line each.
    lines: Vec<String>,
    failed: bool,
    /// What was learned before a run that went to its end, which may
    /// have changed it.
    changed: Option<Learned>,
}

/// The bodies learned, a row each: "Canon EOS R5m2", "ISO 100, 200", and
/// whether an ISO of it is new, or its number another, since `before`.
fn rows(learned: &Learned, before: &Learned) -> Vec<LearnedCamera> {
    learned
        .bodies()
        .map(|(camera, isos)| {
            let added = isos
                .iter()
                .any(|&iso| learned.zero_of(camera, iso) != before.zero_of(camera, iso));
            let isos: Vec<String> = isos.iter().map(u32::to_string).collect();
            LearnedCamera {
                camera: camera.into(),
                isos: tr!("ISO {isos}", isos = isos.join(", ")).into(),
                added,
            }
        })
        .collect()
}

/// What a run that went to its end says: what it learned, how many ISOs
/// it did not, their DNGs disagreeing, and how many DNGs of Adobe's it
/// could not use; which they are is in the log. A camera's own DNG was
/// never one of a pair, and is not counted.
fn end_lines(lessons: &[Lesson], changed: usize, refused: usize) -> Vec<String> {
    let mut out = vec![if lessons.is_empty() && refused > 0 {
        tr!("Nothing learned.")
    } else if lessons.is_empty() {
        tr!("Nothing learned: no raw here has a DNG that Adobe DNG Converter made of it.")
    } else if changed == 0 {
        tr!("Done: nothing new.")
    } else {
        tr!("Done: learned {n} ISO." | "Done: learned {n} ISOs." % changed)
    }];
    let unlearned = lessons.iter().filter(|l| l.zero.is_err()).count();
    if unlearned > 0 {
        out.push(tr!("{n} ISO was not learned; see the log."
            | "{n} ISOs were not learned; see the log." % unlearned));
    }
    if refused > 0 {
        out.push(tr!("{n} DNG could not be used; see the log."
            | "{n} DNGs could not be used; see the log." % refused));
    }
    out
}

/// A run that broke off: `why`, which may be a path and the system's
/// words or a crash's, goes to the log alone.
fn failed(why: &str) -> Ended {
    tracing::error!("learning brightness: {why}");
    Ended {
        lines: vec![tr!("Nothing learned; see the log.")],
        failed: true,
        changed: None,
    }
}

/// The places Learn may look, in the list's order.
fn places(st: &State) -> Vec<Place> {
    let mut out = Vec::new();
    if library_of(st).is_some() {
        out.push(Place::Library);
    }
    if folder_of(st).is_some() {
        out.push(Place::Open);
    }
    if st.learning.folder.is_some() {
        out.push(Place::Chosen);
    }
    out.push(Place::Choose);
    out
}

/// The place Learn looks in now: the one picked while it is there, or
/// else the first; none until a folder is chosen when there is neither a
/// library nor an open folder.
fn place(st: &State) -> Option<Place> {
    let there = places(st);
    st.learning
        .place
        .filter(|p| there.contains(p))
        .or_else(|| there.first().copied())
        .filter(|p| *p != Place::Choose)
}

/// A folder by its own name, or its whole path when it has none (a
/// drive's top).
fn name_of(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |n| n.to_string_lossy().into(),
    )
}

/// The list of places, and the one looked in.
fn show_places(st: &State, app: &App) {
    let there = places(st);
    let words = |p: &Place| match p {
        Place::Library => tr!("Library"),
        Place::Open => tr!(
            "Open folder: {name}",
            name = folder_of(st).as_deref().map(name_of).unwrap_or_default()
        ),
        Place::Chosen => tr!(
            "Folder: {name}",
            name = st
                .learning
                .folder
                .as_deref()
                .map(name_of)
                .unwrap_or_default()
        ),
        Place::Choose => tr!("Choose folder..."),
    };
    app.set_brightness_places(strings(&there.iter().map(words).collect::<Vec<_>>()));
    let at = place(st).and_then(|p| there.iter().position(|t| *t == p));
    app.set_brightness_place(at.map_or(-1, |i| i as i32));
}

/// The section as it stands, what is learned marked where it is not what
/// it was `before`.
fn show(st: &State, app: &App, before: &Learned) {
    show_places(st, app);
    app.set_brightness_running(!st.learning.idle());
    let rows = rows(&learned::user(), before);
    let first = rows.iter().position(|r| r.added);
    // A row that goes from under a resting pointer hears no leaving.
    app.invoke_hide_tip();
    app.set_brightness_learned(ModelRc::new(VecModel::from(rows)));
    if let Some(first) = first {
        app.set_brightness_first_added(first as i32);
        app.set_brightness_added(app.get_brightness_added() + 1);
    }
}

/// Settings opens: the section with nothing marked, and the words of a
/// run that has ended gone.
pub(crate) fn opened(st: &State, app: &App) {
    if st.learning.idle() {
        app.set_brightness_lines(strings(&[]));
    }
    show(st, app, &learned::user());
}

/// A place picked, by its row. The last asks for a folder, and the list
/// goes back to where it was unless one is chosen.
fn picked(st: &mut State, app: &App, row: usize) {
    let Some(&at) = places(st).get(row) else {
        return;
    };
    if at == Place::Choose {
        let start = st.learning.folder.clone().or_else(|| folder_of(st));
        let home = || dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
        choose(app, start.unwrap_or_else(home));
    } else {
        st.learning.place = Some(at);
        app.set_brightness_lines(strings(&[]));
    }
    show_places(st, app);
}

/// Ask for a folder to look in, opening on `start`.
fn choose(app: &App, start: PathBuf) {
    let app_weak = app.as_weak();
    crate::chooser::choose_folder(
        tr!("Choose a folder of raws and their DNGs"),
        start,
        move |chosen| {
            let _ = app_weak.upgrade_in_event_loop(move |app| {
                if let Some(state) = STATE.with(|s| s.borrow().clone()) {
                    folder_chosen(&mut state.borrow_mut(), &app, chosen);
                }
            });
        },
    );
}

/// The chooser's answer: the folder looked in from here on, nothing on a
/// cancel.
fn folder_chosen(st: &mut State, app: &App, chosen: anyhow::Result<Option<PathBuf>>) {
    match chosen {
        Ok(Some(folder)) => {
            st.learning.folder = Some(folder);
            st.learning.place = Some(Place::Chosen);
            if st.learning.idle() {
                app.set_brightness_lines(strings(&[]));
            }
        }
        Ok(None) => {}
        Err(e) => {
            tracing::error!("choosing a folder to learn brightness from: {e:#}");
            let words = crate::chooser::chooser_missing(&e)
                .unwrap_or_else(|| tr!("The file chooser failed; see the log."));
            app.set_brightness_lines(strings(&[words]));
        }
    }
    show_places(st, app);
}

/// Where the raws and DNGs are, asked for off the window's thread: the
/// library's; the open frame's folder's, and those the browser lists,
/// which may be of the folders under it; or a chosen folder's and those
/// of the folders under it.
enum Pairs {
    Library(PathBuf, Vec<PathBuf>),
    Folder(PathBuf, Vec<PathBuf>),
    Tree(PathBuf),
}

/// The files under `folder`, its subfolders' too, hidden ones, other
/// programs' packages (a Lightroom catalog's previews are DNGs), and
/// links to folders left out. A folder below it that cannot be read is said to
/// the log and passed over. Fewer once `stop` is set.
fn files_under(folder: &Path, stop: &AtomicBool) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let mut left = vec![folder.to_path_buf()];
    while let Some(dir) = left.pop() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if dir == folder => return Err(format!("{}: {e}", dir.display())),
            Err(e) => {
                tracing::warn!("learning brightness: {}: {e}", dir.display());
                continue;
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                if !greycard_core::decode::is_passed_over(&path) {
                    left.push(path);
                }
            } else if !greycard_core::decode::is_hidden(&path) {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

impl Pairs {
    fn files(self, stop: &AtomicBool) -> Result<Vec<PathBuf>, String> {
        match self {
            Pairs::Tree(folder) => files_under(&folder, stop),
            Pairs::Library(index, roots) => greycard_library::Library::open_read_only(&index)
                .and_then(|lib| lib.paths_under_canonical(&roots))
                .map_err(|e| e.to_string()),
            Pairs::Folder(folder, listed) => {
                let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
                    .map_err(|e| format!("{}: {e}", folder.display()))?
                    .filter_map(|e| e.ok().map(|e| e.path()))
                    .filter(|p| !greycard_core::decode::is_hidden(p))
                    .collect();
                files.extend(listed);
                files.sort();
                files.dedup();
                Ok(files)
            }
        }
    }
}

/// Learn from the pairs of the place looked in, on a thread.
fn start(st: &mut State, app: &App) {
    if !st.learning.idle() {
        return;
    }
    let from = match place(st) {
        Some(Place::Library) => library_of(st).map(|(index, roots)| Pairs::Library(index, roots)),
        Some(Place::Open) => folder_of(st).map(|folder| Pairs::Folder(folder, st.files.clone())),
        Some(Place::Chosen) => st.learning.folder.clone().map(Pairs::Tree),
        Some(Place::Choose) | None => None,
    };
    let Some(from) = from else {
        return;
    };
    let Some(store) = st.learning.store() else {
        app.set_brightness_lines(strings(&[tr!(
            "There is no settings folder on this machine."
        )]));
        return;
    };
    let cancel = Arc::new(AtomicBool::new(false));
    st.learning.cancel = Some(cancel.clone());
    app.set_brightness_lines(strings(&[tr!("Looking for the DNGs of raws...")]));
    app.set_brightness_fraction(-1.0);
    st.work
        .jobs
        .start_work(tr!("Learn brightness from DNGs"), 0, Kind::Brightness, true);
    st.work.jobs.show(app);
    show(st, app, &learned::user());
    let app_weak = app.as_weak();
    let post = move |message: Message| {
        let app_weak = app_weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            let (Some(app), Some(state)) = (app_weak.upgrade(), STATE.with(|s| s.borrow().clone()))
            else {
                return;
            };
            heard(&mut state.borrow_mut(), &app, message);
        });
    };
    std::thread::spawn(move || {
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run(from, &store, &cancel, &post)
        }));
        let ended = ran
            .unwrap_or_else(|panic| Err(crate::worker::panic_message(&*panic)))
            .unwrap_or_else(|why| failed(&why));
        post(Message::Finished(ended));
    });
}

/// The run itself: the place's pairs read, and what they teach written
/// over the user's file as it is now and gone by from here on.
fn run(
    from: Pairs,
    store: &Path,
    cancel: &AtomicBool,
    post: &dyn Fn(Message),
) -> Result<Ended, String> {
    let started = std::time::Instant::now();
    let unread = |e: std::io::Error| format!("{}: {e}", store.display());
    // One that will not read is said before the long part, not after.
    Learned::read(store).map_err(unread)?;
    let files = from.files(cancel)?;
    let mut refused = 0;
    let mut last: Option<std::time::Instant> = None;
    let mut count = |comparing, done, of| {
        if done == of || last.is_none_or(|t| t.elapsed() >= TICK) {
            last = Some(std::time::Instant::now());
            post(Message::Count {
                comparing,
                done,
                of,
            });
        }
    };
    let lessons = learn::learn(&files, cancel, |step| match step {
        Step::Finding { done, of } => count(false, done, of),
        Step::Comparing { done, of } => count(true, done, of),
        Step::Read(read) => match &read.result {
            Ok(pair) => tracing::info!(
                "learning brightness: {}: {} at ISO {}, {:+.2}",
                read.dng.display(),
                pair.camera,
                pair.iso,
                pair.zero
            ),
            Err(Refused::NotAdobes) => {}
            Err(why) => {
                refused += 1;
                tracing::info!("learning brightness: {}: {why}", read.dng.display());
            }
        },
    });
    if cancel.load(Ordering::Relaxed) {
        return Ok(Ended {
            lines: vec![tr!("Stopped: nothing learned.")],
            failed: false,
            changed: None,
        });
    }
    let mut known = Learned::read(store).map_err(unread)?;
    let before = known.clone();
    let changed = learn::keep(&lessons, &mut known);
    if changed > 0 {
        known.write(store).map_err(unread)?;
    }
    for l in &lessons {
        if let Err((low, high)) = l.zero {
            let kept = match known.zero_of(&l.camera, l.iso) {
                Some(zero) => format!("; {zero:+.2} stays, learned before"),
                None => String::new(),
            };
            tracing::warn!(
                "learning brightness: {} at ISO {} is not learned: its {} DNGs disagree, \
                 {low:+.2} to {high:+.2}{kept}",
                l.camera,
                l.iso,
                l.pairs
            );
        }
    }
    let lines = end_lines(&lessons, changed, refused);
    learned::follow(known);
    tracing::info!(
        "learning brightness: {} of {} files, {changed} learned, {refused} refused in {:.1} s",
        lessons.len(),
        files.len(),
        started.elapsed().as_secs_f64()
    );
    Ok(Ended {
        lines,
        failed: false,
        changed: Some(before),
    })
}

fn heard(st: &mut State, app: &App, message: Message) {
    let job = st.work.jobs.running_of(Kind::Brightness);
    match message {
        Message::Count {
            comparing,
            done,
            of,
        } => {
            // Stop's words stand until the run ends.
            let stopping = |c: &Arc<AtomicBool>| c.load(Ordering::Relaxed);
            if st.learning.cancel.as_ref().is_none_or(stopping) {
                return;
            }
            let words = if comparing {
                tr!(
                    "Comparing raws and DNGs: {done} of {of}",
                    done = done,
                    of = of
                )
            } else {
                tr!("Reading DNGs: {done} of {of}", done = done, of = of)
            };
            // The bar is the comparing's, which is what takes the time.
            let fraction = if comparing {
                done as f32 / of.max(1) as f32
            } else {
                -1.0
            };
            app.set_brightness_fraction(fraction);
            app.set_brightness_lines(strings(std::slice::from_ref(&words)));
            if let Some(id) = job {
                st.work.jobs.progress_of(id, done, of, words);
                st.work.jobs.show(app);
            }
        }
        Message::Finished(ended) => {
            // Stop pressed as the numbers were being kept came too late.
            let stopped = st
                .learning
                .cancel
                .take()
                .is_some_and(|c| c.load(Ordering::Relaxed))
                && ended.changed.is_none();
            if let Some(id) = job {
                if ended.failed {
                    st.work.jobs.mark_failed(id);
                }
                let line = ended.lines.first().cloned().unwrap_or_default();
                st.work.jobs.finish(id, stopped, line);
                st.work.jobs.show(app);
            }
            app.set_brightness_fraction(-1.0);
            app.set_brightness_lines(strings(&ended.lines));
            let before = ended.changed.as_ref();
            show(st, app, before.unwrap_or(&learned::user()));
            if before.is_some() {
                starts_again(st, app);
            }
        }
    }
}

/// Forget every number learned: the user's file emptied, and the frames
/// held back at their bodies' own.
fn clear(st: &mut State, app: &App) {
    if !st.learning.idle() {
        return;
    }
    let Some(store) = st.learning.store() else {
        return;
    };
    if let Err(e) = Learned::default().write(&store) {
        tracing::error!("clearing learned brightness: {}: {e}", store.display());
        app.set_brightness_lines(strings(&[tr!("Not cleared; see the log.")]));
        return;
    }
    learned::follow(Learned::default());
    app.set_brightness_lines(strings(&[]));
    show(st, app, &Learned::default());
    starts_again(st, app);
}

/// The stops learned now for each of `files`, a maker's raws: from the
/// index's rows, which open no file, and from the raw's own head for one
/// the index has no row for.
fn learned_for(files: &[PathBuf], index: Option<&Path>) -> HashMap<PathBuf, Option<f32>> {
    let rows = index
        .and_then(|p| greycard_library::Library::open_read_only(p).ok())
        .and_then(|lib| {
            lib.rows_of_with(files, &mut greycard_library::key_folder)
                .ok()
        })
        .unwrap_or_default();
    files
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let start = rows
                .get(i)
                .and_then(|r| r.as_ref()?.start)
                .unwrap_or_else(|| greycard_edit_io::on_disk::frame_start(f));
            (f.clone(), start.learned)
        })
        .collect()
}

/// What is learned has changed: every raw held is asked for its stops
/// again, off the window's thread, and follows them ([`follow`]). A list
/// whose read was out meanwhile asks as it lands ([`follow_read`]), and a
/// sidecar's takes the row's (`rows::take`).
fn starts_again(st: &mut State, app: &App) {
    let index = st.views.index_path.clone();
    let files: Vec<PathBuf> = st
        .files
        .iter()
        .filter(|f| greycard_core::decode::is_raw_path(f) && !greycard_core::decode::may_be_dng(f))
        .cloned()
        .collect();
    // Counted though there is none: an answer still out is for another
    // list.
    st.learning.asked += 1;
    let asked = st.learning.asked;
    if files.is_empty() {
        return;
    }
    let app_weak = app.as_weak();
    std::thread::spawn(move || {
        let stops = learned_for(&files, index.as_deref());
        let _ = slint::invoke_from_event_loop(move || {
            let (Some(app), Some(state)) = (app_weak.upgrade(), STATE.with(|s| s.borrow().clone()))
            else {
                return;
            };
            let mut st = state.borrow_mut();
            if st.learning.asked == asked {
                follow(&mut st, &app, &stops);
            }
        });
    });
}

/// A list just read, `by` what was learned as its read began: asked for
/// its stops again when something was learned or forgotten since, or
/// when that is not known and something was in this session.
pub(crate) fn follow_read(st: &mut State, app: &App, by: Option<&Arc<Learned>>) {
    let same = match by {
        Some(by) => Arc::ptr_eq(by, &learned::user()),
        None => st.learning.asked == 0,
    };
    if !same {
        starts_again(st, app);
    }
}

/// The frames held brought to `stops`, what is learned for each file:
/// its row's start and its sidecar's lines nobody has developed. The
/// frame on screen shows and develops from there, and its Original with
/// it.
fn follow(st: &mut State, app: &App, stops: &HashMap<PathBuf, Option<f32>>) {
    let moved = crate::panel::prefs::starts_moved(st, app, |st| {
        let mut moved = Vec::new();
        for file in 0..st.files.len().min(st.sidecars.len()) {
            let Some(&learned) = stops.get(&st.files[file]) else {
                continue;
            };
            if let Some(start) = st.from_row.get_mut(file).and_then(|r| r.start.as_mut()) {
                start.learned = learned;
            }
            if greycard_edit_io::on_disk::follow_learned(&mut st.sidecars[file], learned) {
                moved.push(file);
            }
        }
        moved
    });
    crate::panel::original::drop_picture(st);
    crate::panel::history::show_history(st, app);
    app.window().request_redraw();
    tracing::info!("brightness learned: {moved} frame(s) held follow");
}

pub(crate) fn install(app: &App, state: &Rc<Shared>) {
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_brightness_place_chosen(move |row| {
            if let (Some(app), Ok(row)) = (app_weak.upgrade(), usize::try_from(row)) {
                picked(&mut state.borrow_mut(), &app, row);
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_brightness_learn(move || {
            if let Some(app) = app_weak.upgrade() {
                start(&mut state.borrow_mut(), &app);
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_brightness_clear(move || {
            if let Some(app) = app_weak.upgrade() {
                clear(&mut state.borrow_mut(), &app);
            }
        });
    }
    {
        let (state, app_weak) = (state.clone(), app.as_weak());
        app.on_brightness_cancel(move || {
            let Some(app) = app_weak.upgrade() else {
                return;
            };
            let mut st = state.borrow_mut();
            let Some(cancel) = &st.learning.cancel else {
                return;
            };
            cancel.store(true, Ordering::Relaxed);
            app.set_brightness_lines(strings(&[tr!("Stopping...")]));
            if let Some(id) = st.work.jobs.running_of(Kind::Brightness) {
                st.work.jobs.stopping(id);
                st.work.jobs.show(&app);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use greycard_core::testing::converted::File;
    use greycard_edit::Edit;
    use slint::Model;

    fn lesson(iso: u32, zero: Result<f32, (f32, f32)>) -> Lesson {
        Lesson {
            camera: "Canon EOS R5m2".into(),
            iso,
            pairs: 1,
            zero,
            body: 0.8,
        }
    }

    /// What a run says at its end, and what is learned body by body.
    #[test]
    fn the_end_says_what_was_learned_and_what_was_not() {
        let said = end_lines(&[], 0, 0);
        assert!(said[0].starts_with("Nothing learned"), "{said:?}");
        assert_eq!(said.len(), 1);
        assert_eq!(
            end_lines(&[], 0, 3),
            ["Nothing learned.", "3 DNGs could not be used; see the log."]
        );
        let lessons = [lesson(100, Ok(0.64)), lesson(200, Err((0.6, 0.8)))];
        assert_eq!(
            end_lines(&lessons, 1, 2),
            [
                "Done: learned 1 ISO.",
                "1 ISO was not learned; see the log.",
                "2 DNGs could not be used; see the log.",
            ]
        );
        assert_eq!(end_lines(&lessons[..1], 0, 0), ["Done: nothing new."]);
        // However many disagree, one line.
        let many: Vec<Lesson> = (1..=9).map(|i| lesson(i * 100, Err((0.6, 0.8)))).collect();
        assert_eq!(
            end_lines(&many, 0, 0),
            [
                "Done: nothing new.",
                "9 ISOs were not learned; see the log."
            ]
        );
        assert_eq!(end_lines(&lessons[..1], 3, 0), ["Done: learned 3 ISOs."]);
        let mut l = Learned::default();
        l.set("Canon EOS R5m2", 400, 0.6);
        l.set("Canon EOS R5m2", 100, 0.64);
        let shown = |l: &Learned, before: &Learned| -> Vec<(String, String, bool)> {
            rows(l, before)
                .into_iter()
                .map(|r| (r.camera.into(), r.isos.into(), r.added))
                .collect()
        };
        let row = |added| ("Canon EOS R5m2".into(), "ISO 100, 400".into(), added);
        assert_eq!(shown(&l, &l), [row(false)]);
        // Marked for an ISO that is new, and for one at another number.
        let mut before = Learned::default();
        assert_eq!(shown(&l, &before), [row(true)]);
        before.set("Canon EOS R5m2", 400, 0.6);
        before.set("Canon EOS R5m2", 100, 0.7);
        assert_eq!(shown(&l, &before), [row(true)]);
    }

    /// The places to look in: the open folder by its name, the library
    /// first once there is one, and a folder chosen, which is looked in
    /// from then on; a chooser canceled leaves the place as it was. With
    /// neither a library nor an open folder nothing is picked.
    #[test]
    fn the_places_are_the_library_the_open_folder_and_one_chosen() {
        use crate::testing::{state_for, window};
        let dir = greycard_core::testing::Scratch::new("learn-places");
        let open = dir.path().join("Iceland");
        let raw = open.join("a.nef");
        let app = window(1);
        let (state, _worker) = state_for(&app, vec![raw]);
        let mut st = state.borrow_mut();
        st.views.index_path = None;
        let shown = || -> (Vec<String>, i32) {
            let places = app.get_brightness_places();
            (
                places.iter().map(Into::into).collect(),
                app.get_brightness_place(),
            )
        };
        let words = |w: &[&str]| w.iter().map(|w| w.to_string()).collect::<Vec<_>>();
        opened(&st, &app);
        assert_eq!(
            shown(),
            (words(&["Open folder: Iceland", "Choose folder..."]), 0)
        );
        // Picked, the last row stands in the window until it is put back.
        app.set_brightness_place(1);
        picked(&mut st, &app, 1);
        folder_chosen(&mut st, &app, Ok(None));
        assert_eq!(shown().1, 0);
        // A chooser that breaks says so, and why to the log alone.
        folder_chosen(&mut st, &app, Err(anyhow::anyhow!("/tmp/x: denied")));
        assert_eq!(
            app.get_brightness_lines().row_data(0).unwrap(),
            "The file chooser failed; see the log."
        );
        folder_chosen(&mut st, &app, Ok(Some(dir.path().join("Tests"))));
        assert_eq!(
            shown(),
            (
                words(&["Open folder: Iceland", "Folder: Tests", "Choose folder..."]),
                1
            )
        );
        picked(&mut st, &app, 0);
        assert_eq!(place(&st), Some(Place::Open));
        st.learning = Learning::default();
        st.files.clear();
        st.current = None;
        opened(&st, &app);
        assert_eq!(shown(), (words(&["Choose folder..."]), -1));
        start(&mut st, &app);
        assert!(st.learning.idle(), "nowhere to look");
    }

    /// A folder chosen is read with the folders under it, so its raws
    /// and DNGs may each have their own; a hidden one is not, nor another
    /// program's package.
    #[test]
    fn a_chosen_folder_is_read_with_those_under_it() {
        let dir = greycard_core::testing::Scratch::new("learn-tree");
        let mut want = Vec::new();
        for (name, listed) in [
            ("a.nef", true),
            ("dngs/a.dng", true),
            ("dngs/more/b.dng", true),
            (".hidden/c.dng", false),
            ("Trip Smart Previews.lrdata/d.dng", false),
        ] {
            let f = dir.path().join(name);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(&f, b"x").unwrap();
            if listed {
                want.push(f);
            }
        }
        want.sort();
        let go = AtomicBool::new(false);
        assert_eq!(files_under(dir.path(), &go).unwrap(), want);
        assert!(files_under(&dir.path().join("gone"), &go).is_err());
    }

    /// Learning over the folder open: the file is written, and the raws
    /// held start at what it taught at once, but for one with an edit,
    /// which keeps its brightness and takes the new start on Reset, and a
    /// list whose read began before it asks again. At
    /// another ISO, and the DNG itself, nothing moves. Clear puts every
    /// one back. A run stopped keeps nothing.
    #[test]
    fn frames_held_follow_what_is_learned_and_what_is_cleared() {
        use crate::testing::{state_for, window};
        let dir = greycard_core::testing::Scratch::new("learn-brightness");
        let write = |name: &str, file: File| {
            let f = dir.path().join(name);
            std::fs::write(&f, file.bytes()).unwrap();
            f
        };
        let faster = File {
            iso: 200,
            ..File::RAW
        };
        let files = vec![
            write("a.nef", File::RAW),
            write("b.nef", File::RAW),
            write("c.nef", faster),
            write("a.dng", File::dng("a.nef")),
        ];
        let app = window(4);
        let (state, _worker) = state_for(&app, files.clone());
        let mut st = state.borrow_mut();
        let store = dir.path().join("kept").join("baselines.json");
        st.learning.store = Some(store.clone());
        let mut brighter = st.sidecars[1].current().clone();
        brighter.light.exposure = 0.5;
        assert!(st.sidecars[1].record(brighter.clone()));
        let lifts = |st: &State| -> Vec<Option<f32>> {
            st.sidecars
                .iter()
                .map(|s| s.current().learned_lift)
                .collect()
        };
        let from = || Pairs::Folder(dir.path().to_path_buf(), files.clone());
        let quiet = |_: Message| {};

        let stopped = run(from(), &store, &AtomicBool::new(true), &quiet).unwrap();
        assert!(stopped.changed.is_none() && !store.exists());

        let counts = std::cell::RefCell::new(Vec::new());
        let ended = run(from(), &store, &AtomicBool::new(false), &|m| {
            if let Message::Count { comparing, of, .. } = m {
                counts.borrow_mut().push((comparing, of));
            }
        })
        .unwrap();
        assert_eq!(*counts.borrow(), [(false, 1), (true, 1)]);
        assert_eq!(ended.lines, ["Done: learned 1 ISO."]);
        assert!(!Learned::read(&store).unwrap().is_empty());
        assert_eq!(lifts(&st), [None; 4], "nothing moves before they follow");
        let stops = learned_for(&files[..3], None);
        follow(&mut st, &app, &stops);
        let learned = lifts(&st)[0].expect("learned");
        assert!(learned < 0.0, "{learned}");
        assert_eq!(lifts(&st), [Some(learned), None, None, None]);
        assert!(!st.sidecars[0].line.recorded(), "still nobody's edit");
        assert_eq!(*st.sidecars[1].current(), brighter);
        let original: Edit = crate::panel::reset::original_of(&st, 1).unwrap();
        assert_eq!(original.learned_lift, Some(learned));
        let added = app.get_brightness_added();
        show(&st, &app, &ended.changed.unwrap());
        let row = app.get_brightness_learned().row_data(0).unwrap();
        assert_eq!(
            (row.camera.as_str(), row.isos.as_str()),
            ("Synthetic Taught", "ISO 100")
        );
        assert!(row.added);
        assert_eq!(app.get_brightness_added(), added + 1);
        opened(&st, &app);
        assert!(!app.get_brightness_learned().row_data(0).unwrap().added);
        assert_eq!(app.get_brightness_added(), added + 1, "not lit again");

        // A list read under what was learned then, and one read now.
        let asked = st.learning.asked;
        follow_read(&mut st, &app, Some(&learned::user()));
        assert_eq!(st.learning.asked, asked);
        let before = Arc::new(Learned::default());
        follow_read(&mut st, &app, Some(&before));
        assert_eq!(st.learning.asked, asked + 1);

        // An edit begun at what was learned, for Reset once it is not.
        let mut begun = st.sidecars[0].current().clone();
        begun.light.exposure = 0.3;
        assert!(st.sidecars[0].record(begun));
        clear(&mut st, &app);
        assert!(Learned::read(&store).unwrap().is_empty());
        assert_eq!(app.get_brightness_learned().row_count(), 0);
        let stops = learned_for(&files[..3], None);
        follow(&mut st, &app, &stops);
        assert_eq!(lifts(&st), [Some(learned), None, None, None]);
        assert_eq!(*st.sidecars[1].current(), brighter);
        let original: Edit = crate::panel::reset::original_of(&st, 0).unwrap();
        assert_eq!(original.learned_lift, None, "forgotten");

        // A file that will not read ends a run before it begins, and its
        // path is for the log.
        std::fs::write(&store, "{").unwrap();
        let why = run(from(), &store, &AtomicBool::new(false), &|_| {
            panic!("begun")
        })
        .err()
        .expect("unread");
        assert!(why.contains("baselines.json"), "{why}");
        assert_eq!(failed(&why).lines, ["Nothing learned; see the log."]);

        // Nor does Clear show why the file cannot be written: here its
        // folder is a file.
        st.learning.store = Some(files[0].join("baselines.json"));
        clear(&mut st, &app);
        assert_eq!(
            app.get_brightness_lines().row_data(0).unwrap(),
            "Not cleared; see the log."
        );
    }

    /// A run is a row on the jobs list, its counts go to the section, and
    /// its end leaves its words there; Stop's words stand over a count
    /// behind it.
    #[test]
    fn a_run_says_where_it_is_and_how_it_ended() {
        use crate::testing::{folder, state_for, window};
        let app = window(1);
        let (state, _worker) = state_for(&app, folder(1));
        let begin = |st: &mut State| {
            st.learning.cancel = Some(Arc::new(AtomicBool::new(false)));
            st.work
                .jobs
                .start_work("Learn".into(), 0, Kind::Brightness, true);
            opened(st, &app);
        };
        let count = |done| Message::Count {
            comparing: true,
            done,
            of: 4,
        };
        let line = || app.get_brightness_lines().row_data(0).unwrap_or_default();
        begin(&mut state.borrow_mut());
        assert!(app.get_brightness_running());
        heard(&mut state.borrow_mut(), &app, count(1));
        assert_eq!(line(), "Comparing raws and DNGs: 1 of 4");
        assert_eq!(app.get_brightness_fraction(), 0.25);
        app.invoke_brightness_cancel();
        assert_eq!(line(), "Stopping...");
        heard(&mut state.borrow_mut(), &app, count(2));
        assert_eq!(line(), "Stopping...");
        let end = |st: &mut State, failed| {
            let ended = Ended {
                lines: vec!["Over.".into()],
                failed,
                changed: None,
            };
            heard(st, &app, Message::Finished(ended));
        };
        end(&mut state.borrow_mut(), false);
        assert_eq!(line(), "Over.");
        assert!(!app.get_brightness_running());
        assert!(state.borrow().learning.idle());
        begin(&mut state.borrow_mut());
        end(&mut state.borrow_mut(), true);
        assert!(
            app.get_jobs().iter().any(|j| j.can_dismiss),
            "said as failed"
        );
    }

    fn learned_rows(cameras: usize, added: Option<usize>) -> ModelRc<LearnedCamera> {
        let row = |i| LearnedCamera {
            camera: format!("Camera {i}").into(),
            isos: "ISO 100".into(),
            added: added == Some(i),
        };
        ModelRc::new(VecModel::from((0..cameras).map(row).collect::<Vec<_>>()))
    }

    /// The section in Settings: Learn off with nowhere to look, Stop in
    /// its place while a run is under way, and Clear, which asks in the
    /// list's header first and forgets nothing on Cancel.
    #[test]
    fn clear_asks_first_and_stop_stands_in_learns_place() {
        use crate::testing::{all_by_id, settle, window};
        let app = window(1);
        let id = |id: &str| all_by_id(&app, &format!("RawBrightness::{id}"));
        let enabled = |name: &str| id(name)[0].accessible_enabled().unwrap();
        app.set_settings_category("Editing".into());
        app.set_brightness_places(strings(&["Library".into(), "Choose folder...".into()]));
        app.set_settings_open(true);
        settle(&app);
        assert!(!enabled("learn-button"), "nowhere to look");
        assert!(id("clear-button").is_empty(), "nothing learned");
        app.set_brightness_place(0);
        app.set_brightness_learned(learned_rows(2, None));
        settle(&app);
        assert!(enabled("learn-button"));

        let cleared = Rc::new(std::cell::Cell::new(0));
        let count = cleared.clone();
        app.on_brightness_clear(move || count.set(count.get() + 1));
        id("clear-button")[0].invoke_accessible_default_action();
        settle(&app);
        assert!(id("clear-button").is_empty() && cleared.get() == 0);
        id("keep-button")[0].invoke_accessible_default_action();
        settle(&app);
        assert!(id("clear-now-button").is_empty() && cleared.get() == 0);
        // Escape is Cancel while it asks, and closes the sheet after.
        let escape = || {
            let text: slint::SharedString = slint::platform::Key::Escape.into();
            let w = app.window();
            w.dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.clone() });
            w.dispatch_event(slint::platform::WindowEvent::KeyReleased { text });
            settle(&app);
        };
        id("clear-button")[0].invoke_accessible_default_action();
        settle(&app);
        escape();
        assert!(id("keep-button").is_empty() && app.get_settings_open());
        escape();
        assert!(!app.get_settings_open());
        app.set_settings_open(true);
        settle(&app);
        // Another category and back: no longer asked.
        id("clear-button")[0].invoke_accessible_default_action();
        settle(&app);
        app.set_settings_category("Library".into());
        settle(&app);
        app.set_settings_category("Editing".into());
        settle(&app);
        assert!(id("keep-button").is_empty());
        id("clear-button")[0].invoke_accessible_default_action();
        settle(&app);
        id("clear-now-button")[0].invoke_accessible_default_action();
        settle(&app);
        assert_eq!(cleared.get(), 1);

        app.set_brightness_running(true);
        settle(&app);
        assert!(enabled("stop-button") && id("learn-button").is_empty());
        assert!(!enabled("clear-button"), "not under a run");
    }

    /// The list scrolls past a few cameras, and to the first one a run
    /// added.
    #[test]
    fn the_list_scrolls_to_what_a_run_added() {
        use crate::testing::{all_by_id, bounds_of, settle, window, words_of};
        let app = window(1);
        app.set_settings_category("Editing".into());
        app.set_brightness_learned(learned_rows(12, None));
        app.set_settings_open(true);
        settle(&app);
        // Whole in the list: one cut by its edge is found too.
        let list = bounds_of(&all_by_id(&app, "RawBrightness::rows")[0]);
        let shows = |i: usize| {
            all_by_id(&app, "RawBrightness::camera-name")
                .iter()
                .filter(|name| words_of(name) == format!("Camera {i}"))
                .map(bounds_of)
                .any(|(at, size)| {
                    at.y >= list.0.y - 0.5 && at.y + size.height <= list.0.y + list.1.height + 0.5
                })
        };
        assert!(shows(0) && !shows(11));
        app.set_brightness_learned(learned_rows(12, Some(11)));
        app.set_brightness_first_added(11);
        app.set_brightness_added(1);
        settle(&app);
        assert!(shows(11) && !shows(0));

        // With another category on screen it waits for its own.
        app.set_settings_category("Interface".into());
        settle(&app);
        app.set_brightness_learned(learned_rows(12, Some(0)));
        app.set_brightness_first_added(0);
        app.set_brightness_added(2);
        settle(&app);
        app.set_settings_category("Editing".into());
        settle(&app);
        assert!(shows(0) && !shows(11));
    }

    /// A camera's ISOs the row cuts are whole at the pointer, over the
    /// sheet, and gone with a scroll, the rows, or the sheet; ISOs that
    /// fit say nothing.
    #[test]
    fn isos_the_row_cuts_are_whole_at_the_pointer() {
        use crate::testing::{folder, rest_on_id, settle, state_for, window};
        let app = window(1);
        let (state, _worker) = state_for(&app, folder(1));
        let isos = |n: u32| -> String {
            let all: Vec<String> = (1..=n).map(|i| (i * 100).to_string()).collect();
            format!("ISO {}", all.join(", "))
        };
        let show = |first: &str| {
            let rows: Vec<LearnedCamera> = (0..12)
                .map(|i| LearnedCamera {
                    camera: format!("Camera {i}").into(),
                    isos: if i == 0 { first } else { "ISO 100" }.into(),
                    added: false,
                })
                .collect();
            app.set_brightness_learned(ModelRc::new(VecModel::from(rows)));
            settle(&app);
        };
        app.set_settings_category("Editing".into());
        app.set_settings_open(true);
        show("ISO 100, 200");
        rest_on_id(&app, "RawBrightness::camera-isos");
        assert_eq!(app.get_tip_text(), "");
        let long = isos(30);
        show(&long);
        let up = || {
            let at = rest_on_id(&app, "RawBrightness::camera-isos");
            assert_eq!(app.get_tip_text(), long.as_str());
            at
        };
        let (x, y) = up();
        let position = slint::LogicalPosition::new(x, y);
        let moved = || {
            app.window()
                .dispatch_event(slint::platform::WindowEvent::PointerMoved { position });
            slint::platform::update_timers_and_animations();
        };
        assert_eq!(
            i_slint_backend_testing::ElementHandle::find_by_element_id(&app, "App::tip-box")
                .count(),
            1,
            "drawn over the sheet"
        );
        // Less than half a row: the pointer is still on it.
        app.window()
            .dispatch_event(slint::platform::WindowEvent::PointerScrolled {
                position,
                delta_x: 0.0,
                delta_y: -8.0,
            });
        slint::platform::update_timers_and_animations();
        assert_eq!(app.get_tip_text(), "", "a scroll takes it down");

        // Nor does one come up for a row moved before it rested there.
        show(&long);
        moved();
        app.set_brightness_first_added(11);
        app.set_brightness_added(1);
        for _ in 0..10 {
            i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(100));
            slint::platform::update_timers_and_animations();
        }
        assert_eq!(app.get_tip_text(), "", "of a row moved away");
        app.set_brightness_first_added(0);
        app.set_brightness_added(2);

        show(&long);
        up();
        super::show(&state.borrow(), &app, &learned::user());
        slint::platform::update_timers_and_animations();
        assert_eq!(app.get_tip_text(), "", "and so do other rows");

        show(&long);
        up();
        app.set_settings_open(false);
        slint::platform::update_timers_and_animations();
        assert_eq!(app.get_tip_text(), "", "and the sheet's closing");
    }
}
