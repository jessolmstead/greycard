//! The brightness block of the camera match's sheet: where a body's raws
//! open, learned from the user's own raws and the DNGs Adobe DNG
//! Converter made of them (`greycard_edit_io::learn`), over the sheet's
//! scope.
//!
//! Learn reads the scope's pairs on a thread and keeps what they teach
//! in the user's file (`greycard_edit::learned::store_path`); Clear
//! empties it. Either way the frames held follow at once
//! ([`starts_again`]): one nobody has developed starts where its body's
//! raws open now, the one on screen included, and an edit already made
//! keeps its brightness.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use greycard_edit::learned::{self, Learned};
use greycard_edit_io::learn::{self, Lesson, Refused, Step};
use slint::ComponentHandle;

use crate::jobs::Kind;
use crate::panel::camera_match::{LIBRARY, folder_of, library_of, strings};
use crate::{App, STATE, Shared, State, tr};

/// How often a count is passed on to the window.
const TICK: std::time::Duration = std::time::Duration::from_millis(100);

/// The block's state between its callbacks.
#[derive(Default)]
pub(crate) struct Learning {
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
    /// The words to leave in the block, a line each.
    lines: Vec<String>,
    failed: bool,
    /// What is learned is not what it was.
    changed: bool,
}

/// The bodies learned, a line each: "Canon EOS R5m2: ISO 100, 200".
fn kept_lines(learned: &Learned) -> Vec<String> {
    learned
        .bodies()
        .map(|(camera, isos)| {
            let isos: Vec<String> = isos.iter().map(u32::to_string).collect();
            tr!(
                "{camera}: ISO {isos}",
                camera = camera,
                isos = isos.join(", ")
            )
        })
        .collect()
}

/// What a run that went to its end says: what it learned, the pairs that
/// disagree, and how many DNGs of Adobe's it could not use. A camera's
/// own DNG was never one of a pair, and is not counted.
fn end_lines(lessons: &[Lesson], changed: usize, refused: usize) -> Vec<String> {
    let mut out = vec![if lessons.is_empty() {
        tr!("Nothing learned: no raw here has a DNG that Adobe DNG Converter made of it.")
    } else if changed == 0 {
        tr!("Done: nothing new.")
    } else {
        tr!("Done: {n} camera and ISO learned." | "Done: {n} cameras and ISOs learned." % changed)
    }];
    out.extend(lessons.iter().filter(|l| l.zero.is_err()).map(|l| {
        tr!(
            "{camera} at ISO {iso} is not learned: its DNGs disagree.",
            camera = l.camera,
            iso = l.iso
        )
    }));
    if refused > 0 {
        out.push(tr!("{n} DNG could not be used; see the log."
            | "{n} DNGs could not be used; see the log." % refused));
    }
    out
}

/// The block as it stands.
pub(crate) fn show(st: &State, app: &App) {
    app.set_brightness_running(!st.learning.idle());
    app.set_brightness_kept(strings(&kept_lines(&learned::user())));
}

/// Where the sheet's scope has its raws and DNGs, asked for off the
/// window's thread: the library's; or the open frame's folder's, and
/// those the browser lists, which may be of the folders under it.
enum Pairs {
    Library(PathBuf, Vec<PathBuf>),
    Folder(PathBuf, Vec<PathBuf>),
}

impl Pairs {
    fn files(self) -> Result<Vec<PathBuf>, String> {
        match self {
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

/// Learn from the pairs of the sheet's scope, on a thread.
fn start(st: &mut State, app: &App) {
    if !st.learning.idle() || st.camera_match.running() {
        return;
    }
    let from = match (library_of(st), folder_of(st)) {
        (Some((index, roots)), _) if app.get_match_scope() == LIBRARY => {
            Pairs::Library(index, roots)
        }
        (_, Some(folder)) => Pairs::Folder(folder, st.files.clone()),
        _ => {
            app.set_brightness_lines(strings(&[tr!("no folder is open")]));
            return;
        }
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
    show(st, app);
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
            .unwrap_or_else(|why| {
                tracing::error!("learning brightness: {why}");
                Ended {
                    lines: vec![tr!("Nothing learned: {why}", why = why)],
                    failed: true,
                    changed: false,
                }
            });
        post(Message::Finished(ended));
    });
}

/// The run itself: the scope's pairs read, and what they teach written
/// over the user's file as it is now and gone by from here on.
fn run(
    from: Pairs,
    store: &Path,
    cancel: &AtomicBool,
    post: &dyn Fn(Message),
) -> Result<Ended, String> {
    let started = std::time::Instant::now();
    let files = from.files()?;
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
            changed: false,
        });
    }
    let unread = |e: std::io::Error| format!("{}: {e}", store.display());
    let mut known = Learned::read(store).map_err(unread)?;
    let changed = learn::keep(&lessons, &mut known);
    if changed > 0 {
        known.write(store).map_err(unread)?;
    }
    learned::follow(known);
    tracing::info!(
        "learning brightness: {} of {} files, {changed} learned, {refused} refused in {:.1} s",
        lessons.len(),
        files.len(),
        started.elapsed().as_secs_f64()
    );
    Ok(Ended {
        lines: end_lines(&lessons, changed, refused),
        failed: false,
        changed: true,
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
            let stopped = st
                .learning
                .cancel
                .take()
                .is_some_and(|c| c.load(Ordering::Relaxed));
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
            show(st, app);
            if ended.changed {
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
        tracing::warn!("{}: {e}", store.display());
        app.set_brightness_lines(strings(&[tr!("Not cleared: {why}", why = e)]));
        return;
    }
    learned::follow(Learned::default());
    app.set_brightness_lines(strings(&[]));
    show(st, app);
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
/// again, off the window's thread, and follows them ([`follow`]). One
/// listed after this is right as it is read.
fn starts_again(st: &mut State, app: &App) {
    st.learning.asked += 1;
    let asked = st.learning.asked;
    let index = st.views.index_path.clone();
    let files: Vec<PathBuf> = st
        .files
        .iter()
        .filter(|f| greycard_core::decode::is_raw_path(f) && !greycard_core::decode::may_be_dng(f))
        .cloned()
        .collect();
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
            app.set_brightness_lines(strings(&[tr!("stopping after this pair...")]));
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
        let lessons = [lesson(100, Ok(0.64)), lesson(200, Err((0.6, 0.8)))];
        assert_eq!(
            end_lines(&lessons, 1, 2),
            [
                "Done: 1 camera and ISO learned.",
                "Canon EOS R5m2 at ISO 200 is not learned: its DNGs disagree.",
                "2 DNGs could not be used; see the log.",
            ]
        );
        assert_eq!(end_lines(&lessons[..1], 0, 0), ["Done: nothing new."]);
        let mut l = Learned::default();
        l.set("Canon EOS R5m2", 400, 0.6);
        l.set("Canon EOS R5m2", 100, 0.64);
        assert_eq!(kept_lines(&l), ["Canon EOS R5m2: ISO 100, 400"]);
    }

    /// Learning over the folder open: the file is written, and the raws
    /// held start at what it taught at once, but for one with an edit,
    /// which keeps its brightness and takes the new start on Reset. At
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
        assert!(!stopped.changed && !store.exists());

        let counts = std::cell::RefCell::new(Vec::new());
        let ended = run(from(), &store, &AtomicBool::new(false), &|m| {
            if let Message::Count { comparing, of, .. } = m {
                counts.borrow_mut().push((comparing, of));
            }
        })
        .unwrap();
        assert_eq!(*counts.borrow(), [(false, 1), (true, 1)]);
        assert_eq!(ended.lines, ["Done: 1 camera and ISO learned."]);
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
        show(&st, &app);
        let kept: Vec<_> = app.get_brightness_kept().iter().collect();
        assert_eq!(kept, ["Synthetic Taught: ISO 100"]);

        clear(&mut st, &app);
        assert!(Learned::read(&store).unwrap().is_empty());
        assert_eq!(app.get_brightness_kept().row_count(), 0);
        let stops = learned_for(&files[..3], None);
        follow(&mut st, &app, &stops);
        assert_eq!(lifts(&st), [None; 4]);
        assert_eq!(*st.sidecars[1].current(), brighter);
    }

    /// A run is a row on the jobs list, its counts go to the block, and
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
            show(st, &app);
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
        assert_eq!(line(), "stopping after this pair...");
        heard(&mut state.borrow_mut(), &app, count(2));
        assert_eq!(line(), "stopping after this pair...");
        let end = |st: &mut State, failed| {
            let ended = Ended {
                lines: vec!["Over.".into()],
                failed,
                changed: false,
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

    /// The block's buttons on the sheet: Learn and Clear, and Stop in
    /// their place while a run is under way, when Fit is off too.
    #[test]
    fn the_sheet_has_the_blocks_buttons() {
        use crate::testing::{all_by_id, settle, window};
        let app = window(1);
        app.set_brightness_kept(strings(&["Synthetic Taught: ISO 100".to_string()]));
        app.set_match_open(true);
        settle(&app);
        let shown = |id: &str| !all_by_id(&app, &format!("MatchSheet::{id}")).is_empty();
        assert!(shown("learn-button") && shown("clear-button"));
        app.set_brightness_running(true);
        settle(&app);
        assert!(!shown("learn-button") && !shown("clear-button") && shown("stop-learning"));
        app.set_brightness_running(false);
        app.set_brightness_shown(false);
        settle(&app);
        assert!(!shown("learn-button"), "not on a refit's");
    }
}
