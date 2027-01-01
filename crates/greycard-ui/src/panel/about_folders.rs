//! Settings > About's FOLDERS: changing a folder and moving what it
//! holds.
//!
//! A changed folder asks whether to move the old folder's files there
//! now. Move closes what holds the old files open, moves them
//! ([`greycard_folders::move_entries`]), records the new folder in
//! `folders.json`, and points the running editor at it. Leave them
//! records the new folder and leaves the old files where they are. A
//! failed move puts back what moved and keeps the old folder, with the
//! reason in the note and the log.

use std::path::{Path, PathBuf};

use greycard_folders::Kind;
#[cfg(not(test))]
use slint::ComponentHandle;

use crate::{App, tr};

/// The question under way: the folder changed and the folder picked.
#[derive(Clone, Debug)]
struct Asked {
    kind: Kind,
    #[cfg_attr(test, allow(dead_code))]
    from: PathBuf,
    to: PathBuf,
}

/// What was closed or taken on the window's thread before the files
/// move, and put back there once the move and the choice are known.
#[cfg(not(test))]
struct Saved {
    /// The thumbnail cache taken from the worker while the caches move.
    thumbs: Option<greycard_library::Thumbs>,
    /// Whether the library had a roots file beside its index.
    roots_file: bool,
    /// Whether the library had a carrier for the carried sets.
    carrier: bool,
}

thread_local! {
    /// The folder change waiting for the answer to the question.
    static ASKED: std::cell::RefCell<Option<Asked>> = const { std::cell::RefCell::new(None) };
    /// A move is out on its thread; a second change waits.
    static MOVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// What the question's answer left in the note under the rows.
    static NOTE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
    /// What was closed or taken before the move, for the thread that
    /// finishes it on the window's thread.
    #[cfg(not(test))]
    static SAVED: std::cell::RefCell<Option<Saved>> = const { std::cell::RefCell::new(None) };
    /// The last answer in a test: the kind, whether Move was chosen, and
    /// the folder picked.
    #[cfg(test)]
    static ANSWER_IN_TEST: std::cell::RefCell<Option<(Kind, bool, PathBuf)>> =
        const { std::cell::RefCell::new(None) };
    #[cfg(test)]
    static CHOSEN_IN_TEST: std::cell::RefCell<Option<Option<PathBuf>>> =
        const { std::cell::RefCell::new(None) };
    #[cfg(test)]
    static DEFAULT_IN_TEST: std::cell::RefCell<Option<(Kind, Option<PathBuf>)>> =
        const { std::cell::RefCell::new(None) };
}

/// The note under the rows: what the last change said, empty for none.
pub(crate) fn note() -> String {
    NOTE.with(|n| n.borrow().clone()).unwrap_or_default()
}

fn set_note(app: &App, text: String) {
    NOTE.with(|n| *n.borrow_mut() = (!text.is_empty()).then(|| text.clone()));
    app.set_about_folders_note(text.into());
}

fn shown(path: &Path) -> String {
    crate::report::path_shown(path)
}

/// Whether `kind` is kept apart from its default folder, so Use default
/// is offered beside its Change...: a choice is kept, and the chosen
/// folder is not the default folder (by another path or a link).
pub(crate) fn chosen(kind: Kind) -> bool {
    let Some(current) = greycard_folders::location()
        .chosen(kind)
        .map(Path::to_path_buf)
    else {
        return false;
    };
    greycard_folders::default_dir(kind)
        .is_some_and(|default| !greycard_folders::same_folder(&current, &default))
}

/// A row's Use default clicked: the folder greycard uses with no choice
/// is taken as the new folder, with the same question about its files.
pub(crate) fn default_asked(app: &App, row: usize) {
    let Some(kind) = Kind::from_row(row) else {
        return;
    };
    if MOVING.with(|m| m.get()) || ASKED.with(|a| a.borrow().is_some()) {
        return;
    }
    let default = greycard_folders::default_dir(kind);
    #[cfg(test)]
    DEFAULT_IN_TEST.with(|d| *d.borrow_mut() = Some((kind, default.clone())));
    let Some(default) = default else {
        tracing::warn!(
            "folders: {}: no default folder on this machine; unchanged",
            kind.key()
        );
        set_note(app, tr!("The folder was not changed; see the log."));
        return;
    };
    tracing::info!(
        "folders: {}: Use default picked {}; asked whether to move the files now",
        kind.key(),
        default.display()
    );
    picked(app, kind, default);
}

/// A row's Change... clicked: 0 settings, 1 library, 2 caches, 3 log.
pub(crate) fn change_asked(app: &App, row: usize) {
    let Some(kind) = Kind::from_row(row) else {
        return;
    };
    if MOVING.with(|m| m.get()) || ASKED.with(|a| a.borrow().is_some()) {
        return;
    }
    #[cfg(test)]
    {
        let answer = CHOSEN_IN_TEST.with(|c| c.borrow_mut().take()).flatten();
        if let Some(dir) = answer {
            picked(app, kind, dir);
        }
    }
    #[cfg(not(test))]
    {
        let start = greycard_folders::dir(kind)
            .and_then(|d| d.parent().map(std::path::Path::to_path_buf))
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("/"));
        let weak = app.as_weak();
        crate::chooser::choose_folder(tr!("Folder"), start, move |chosen| {
            let _ = weak.upgrade_in_event_loop(move |app| match chosen {
                Ok(Some(dir)) => picked(&app, kind, dir),
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!("folders: file chooser: {e:#}");
                    set_note(&app, crate::chooser::chooser_failed(&e));
                }
            });
        });
    }
}

/// The folder chosen for `kind`: checked, then the question asked. The
/// rows and the running editor are not changed until it is answered.
fn picked(app: &App, kind: Kind, to: PathBuf) {
    let Some(from) = greycard_folders::dir(kind) else {
        tracing::warn!("folders: {}: no current folder; unchanged", kind.key());
        set_note(app, tr!("The folder was not changed; see the log."));
        return;
    };
    if !to.is_absolute() || to.to_str().is_none() {
        tracing::warn!(
            "folders: {}: {}, which is not an absolute Unicode path; unchanged",
            kind.key(),
            to.display()
        );
        set_note(app, tr!("The folder was not changed; see the log."));
        return;
    }
    if greycard_folders::same_folder(&from, &to) {
        return;
    }
    if greycard_folders::overlap(&from, &to) {
        tracing::warn!(
            "folders: {}: {} overlaps {}; unchanged",
            kind.key(),
            to.display(),
            from.display()
        );
        set_note(
            app,
            tr!("Choose a folder that does not contain the current folder and is not inside it."),
        );
        return;
    }
    ASKED.with(|a| {
        *a.borrow_mut() = Some(Asked {
            kind,
            from: from.clone(),
            to: to.clone(),
        })
    });
    tracing::info!(
        "folders: {}: {} picked; asked whether to move the files from {} now",
        kind.key(),
        to.display(),
        from.display()
    );
    set_note(app, String::new());
    app.set_folder_move_title(tr!("Move the files to the new folder?").into());
    app.set_folder_move_dest(shown(&to).into());
    app.set_folder_move_note(
        tr!("Leave them uses the new folder and keeps the files in the old folder.").into(),
    );
    app.set_folder_move_open(true);
}

/// The question answered: Move moves the files there now, Leave them
/// takes the new folder with the old files left where they are.
pub(crate) fn move_answered(app: &App, yes: bool) {
    let Some(asked) = ASKED.with(|a| a.borrow_mut().take()) else {
        return;
    };
    app.set_folder_move_open(false);
    if MOVING.with(|m| m.get()) {
        return;
    }
    #[cfg(test)]
    {
        ANSWER_IN_TEST.with(|a| *a.borrow_mut() = Some((asked.kind, yes, asked.to.clone())));
        set_note(app, String::new());
    }
    #[cfg(not(test))]
    {
        if yes {
            start_move(app, asked);
        } else {
            leave_them(app, asked);
        }
    }
}

/// Keep `to` as `kind`'s folder in `folders.json`: the default folder
/// is kept as no choice at all, so a later default change is followed.
#[cfg(not(test))]
fn remember(kind: Kind, to: &Path) -> std::io::Result<()> {
    let is_default = greycard_folders::default_dir(kind)
        .is_some_and(|default| greycard_folders::same_folder(&default, to));
    greycard_folders::set_chosen(kind, (!is_default).then(|| to.to_path_buf()))
}

/// Leave them: the new folder is the choice and the running editor uses
/// it; the old folder's files stay where they are.
#[cfg(not(test))]
fn leave_them(app: &App, asked: Asked) {
    let old_choice = greycard_folders::location()
        .chosen(asked.kind)
        .map(Path::to_path_buf);
    let saved = quiesce(&asked);
    if let Err(e) = remember(asked.kind, &asked.to) {
        tracing::warn!(
            "folders: {}: the choice of {} not saved: {e}; unchanged",
            asked.kind.key(),
            asked.to.display()
        );
        restore(app, &asked, saved);
        set_note(app, tr!("The folder was not changed; see the log."));
        return;
    }
    if let Some(saved) = saved
        && let Err(e) = rebind(app, &asked, &saved, false)
    {
        tracing::warn!(
            "folders: {}: {} not used: {e}; going back to {}",
            asked.kind.key(),
            asked.to.display(),
            asked.from.display()
        );
        let _ = greycard_folders::set_chosen(asked.kind, old_choice);
        let back = Asked {
            kind: asked.kind,
            from: asked.to.clone(),
            to: asked.from.clone(),
        };
        let _ = rebind(app, &back, &saved, false);
        set_note(app, tr!("The folder was not changed; see the log."));
        return;
    }
    tracing::info!(
        "folders: {}: the files left in {}; the new folder {} is used",
        asked.kind.key(),
        asked.from.display(),
        asked.to.display()
    );
    set_note(app, String::new());
    crate::panel::prefs::show_about(app);
}

/// Move: the files move on a thread of their own after what holds them
/// open is closed on the window's thread.
#[cfg(not(test))]
fn start_move(app: &App, asked: Asked) {
    let saved = quiesce(&asked);
    SAVED.with(|s| *s.borrow_mut() = saved);
    MOVING.with(|m| m.set(true));
    app.set_about_folders_busy(true);
    set_note(app, tr!("Moving the files..."));
    let weak = app.as_weak();
    let (kind, from, to) = (asked.kind, asked.from.clone(), asked.to.clone());
    let spawned = std::thread::Builder::new()
        .name("greycard folders".into())
        .spawn(move || {
            let moved = match kind {
                Kind::Log => crate::log::move_to(&from, &to),
                _ => greycard_folders::move_entries(kind, &from, &to),
            };
            let _ = weak.upgrade_in_event_loop(move |app| {
                finished(&app, kind, from, to, moved);
            });
        });
    if let Err(e) = spawned {
        tracing::warn!(
            "folders: {}: no thread to move the files on: {e}; unchanged",
            asked.kind.key()
        );
        let saved = SAVED.with(|s| s.borrow_mut().take());
        restore(app, &asked, saved);
        MOVING.with(|m| m.set(false));
        app.set_about_folders_busy(false);
        set_note(app, tr!("The folder was not changed; see the log."));
    }
}

/// The move answered on the window's thread: the choice saved and the
/// running editor pointed at the new folder. When the move fails, what
/// moved goes back and the old folder stays.
#[cfg(not(test))]
fn finished(
    app: &App,
    kind: Kind,
    from: PathBuf,
    to: PathBuf,
    moved: Result<Vec<std::ffi::OsString>, String>,
) {
    MOVING.with(|m| m.set(false));
    app.set_about_folders_busy(false);
    let saved = SAVED.with(|s| s.borrow_mut().take());
    let asked = Asked { kind, from, to };
    match moved {
        Ok(names) => {
            if let Err(e) = remember(asked.kind, &asked.to) {
                tracing::warn!(
                    "folders: {}: the choice of {} not saved: {e}; moving the files back",
                    asked.kind.key(),
                    asked.to.display()
                );
                let back = match asked.kind {
                    Kind::Log => crate::log::move_back(&asked.to, &asked.from, &names),
                    _ => greycard_folders::move_back(&asked.to, &asked.from, &names),
                };
                if let Err(r) = back {
                    tracing::warn!(
                        "folders: {}: the files moved back from {}: {r}",
                        asked.kind.key(),
                        asked.to.display()
                    );
                }
                restore(app, &asked, saved);
                set_note(app, tr!("The folder was not changed; see the log."));
                return;
            }
            tracing::info!(
                "folders: {}: {} entries moved from {} to {}; the new folder is used",
                asked.kind.key(),
                names.len(),
                asked.from.display(),
                asked.to.display()
            );
            let mut not_used = false;
            if let Some(saved) = saved
                && let Err(e) = rebind(app, &asked, &saved, true)
            {
                tracing::warn!(
                    "folders: {}: the running editor did not take {}: {e}",
                    asked.kind.key(),
                    asked.to.display()
                );
                not_used = true;
            }
            if not_used {
                set_note(
                    app,
                    tr!("The folder was changed, but greycard could not use it. See the log."),
                );
            } else {
                set_note(app, String::new());
            }
            crate::panel::prefs::show_about(app);
        }
        Err(why) => {
            tracing::warn!(
                "folders: {}: not moved to {}: {why}; the files stay in {}",
                asked.kind.key(),
                asked.to.display(),
                asked.from.display()
            );
            restore(app, &asked, saved);
            set_note(
                app,
                tr!("The files were not moved; they stay in the old folder. See the log."),
            );
        }
    }
}

/// Close what holds the old folder's files open, on the window's thread,
/// before they move: the library's index, watcher and carrier, and the
/// thumbnail cache for the caches. The log's file is closed by the move
/// itself.
#[cfg(not(test))]
fn quiesce(asked: &Asked) -> Option<Saved> {
    let state = crate::STATE.with(|s| s.borrow().clone())?;
    let mut saved = Saved {
        thumbs: None,
        roots_file: false,
        carrier: false,
    };
    match asked.kind {
        Kind::Library => {
            let mut st = state.borrow_mut();
            saved.carrier = st.views.collections.carrier.is_some();
            saved.roots_file = st.views.library.file.is_some();
            if let Some(carrier) = &st.views.collections.carrier {
                carrier.leave();
            }
            st.views.collections.carrier = None;
            st.views.stacks.carrier = None;
            crate::panel::startup::close_index(&mut st);
        }
        Kind::Caches => {
            crate::panel::models::drop_model_sessions();
            if let Some(worker) = crate::WORKER.with(|w| w.borrow().clone()) {
                saved.thumbs = worker
                    .thumb_cache()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take();
                worker.set_thumb_cache(None);
            }
        }
        Kind::Settings | Kind::Log => {}
    }
    Some(saved)
}

/// Put back what was closed or taken when the move did not go ahead, and
/// point the editor at the old folder again.
#[cfg(not(test))]
fn restore(app: &App, asked: &Asked, saved: Option<Saved>) {
    if let Some(saved) = saved {
        let old = Asked {
            kind: asked.kind,
            from: asked.to.clone(),
            to: asked.from.clone(),
        };
        let _ = rebind(app, &old, &saved, false);
    }
}

/// Point the running editor at `asked.to`: the library's index, roots,
/// collections, stacks and carrier; the thumbnail cache and the model
/// store; the log's file; the settings files' paths, presets, saved
/// filters and the export queue. `moved` is whether the files are in
/// `asked.to` already (otherwise they stay in `asked.from`, or the move
/// is being undone).
#[cfg(not(test))]
fn rebind(app: &App, asked: &Asked, saved: &Saved, moved: bool) -> Result<(), std::io::Error> {
    let Some(state) = crate::STATE.with(|s| s.borrow().clone()) else {
        return Ok(());
    };
    let mut st = state.borrow_mut();
    match asked.kind {
        Kind::Log => {
            if !moved {
                crate::log::switch_to(&asked.to)?;
            }
        }
        Kind::Library => {
            let to_db = asked.to.join("library.sqlite");
            rebind_library(&mut st, app, &to_db, saved)?;
            #[cfg(not(windows))]
            crate::panel::assets::folders_moved(&mut st, app);
        }
        Kind::Caches => {
            let cache = saved.thumbs.as_ref().map(|old| {
                greycard_library::Thumbs::at(asked.to.join("thumbs"), old.cap())
                    .with_previews(old.previews_from(), old.preview_cap())
            });
            if let Some(worker) = crate::WORKER.with(|w| w.borrow().clone()) {
                worker.set_thumb_cache(cache);
            }
            rebind_caches(&mut st, app);
        }
        Kind::Settings => {
            rebind_settings(&mut st, app, &asked.from, &asked.to)?;
            #[cfg(windows)]
            crate::panel::assets::folders_moved(&mut st, app);
        }
    }
    Ok(())
}

/// The library's running pieces moved to the database at `to_db`: the
/// roots file, collections, stacks, carrier, reader and indexer. A
/// failed indexer start is an error, so the caller can go back.
#[cfg(not(test))]
fn rebind_library(
    st: &mut crate::State,
    app: &App,
    to_db: &Path,
    saved: &Saved,
) -> Result<(), std::io::Error> {
    let db = to_db.to_path_buf();
    if saved.roots_file {
        st.views.library.file = Some(greycard_library::Roots::path_beside(&db));
    }
    st.views.index_path = Some(db.clone());
    let dir = crate::collections::Store::dir_beside(&db);
    st.views.collections = crate::collections::Store::load(dir.clone());
    st.views.stacks = crate::panel::stacks::load(app, greycard_library::stacks::dir_in(&dir));
    if saved.carrier {
        crate::panel::carried::attach(st, &db);
    }
    crate::panel::collections::show(st, app);
    let app_weak = app.as_weak();
    let started = crate::library::Indexer::start(db.clone(), move |told| {
        let app_weak = app_weak.clone();
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = app_weak.upgrade() {
                crate::library::told(&app, told);
            }
        });
    });
    match started {
        Ok(indexer) => {
            indexer.set_lightroom_takes(st.window.sidecars());
            st.views.index = Some(indexer);
            crate::library::open_reader(st, app);
            crate::library::index_open_folder(st, None);
            crate::roots::start(st, app);
        }
        Err(e) => {
            tracing::warn!(
                "library index: the indexer did not restart for {}: {e}",
                db.display()
            );
            return Err(e);
        }
    }
    crate::roots::show(st, app);
    crate::tree::recounted(st, app);
    Ok(())
}

/// The caches' running pieces: the default model store under the new
/// caches folder, unless the user chose a models folder of their own.
#[cfg(not(test))]
fn rebind_caches(st: &mut crate::State, app: &App) {
    let custom = st.develop.store.as_ref().is_some_and(|s| s.chosen());
    if !custom {
        st.develop.store = greycard_ai::Store::user_in(None).ok();
    }
    let store = st.develop.store.as_ref();
    st.develop.depth_in_store = store.is_some_and(|s| s.have(&greycard_ai::DEPTH));
    app.set_depth_offered(greycard_engine::ai::depth_offered(store));
    let _ = greycard_ai::runtime::status();
    crate::panel::models::show(st, app);
    crate::panel::mask::show_missing(st, app);
    crate::panel::retouch::show_patches(st, &st.develop.edit, app);
}

/// The Settings folder's running paths moved: the settings file, saved
/// filters, the preset store and the export queue.
#[cfg(not(test))]
fn rebind_settings(
    st: &mut crate::State,
    app: &App,
    from: &Path,
    to: &Path,
) -> Result<(), std::io::Error> {
    let old_file = from.join("settings.json");
    let new_file = to.join("settings.json");
    carry_settings(&old_file, &new_file)?;
    if st.window.settings_file.as_deref() == Some(old_file.as_path()) {
        st.window.settings_file = Some(new_file.clone());
    }
    st.views.filter_saved = crate::panel::filter_presets::Store::load(Some(
        crate::panel::filter_presets::path_beside(&new_file),
    ));
    if let Some(queue) = st.work.export_queue_file.clone()
        && queue.parent() == Some(from)
        && let Some(name) = queue.file_name()
    {
        st.work.export_queue_file = Some(to.join(name));
    }
    if st.develop.preset_store.is_some() {
        st.develop.preset_store = greycard_edit::preset::Store::user();
        crate::panel::assets::refresh_presets(st, app);
    }
    Ok(())
}

/// Leave them for Settings keeps the old folder's files where they are,
/// but the active settings file must be in the new folder: otherwise the
/// next change reads a missing file as defaults and saves only that
/// change. A copy of the current settings file goes to the new folder.
fn carry_settings(old_file: &Path, new_file: &Path) -> std::io::Result<()> {
    if new_file.exists() || !old_file.exists() {
        return Ok(());
    }
    if let Some(dir) = new_file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::copy(old_file, new_file).map(drop)
}

/// Give the next Change... in a test `answer`, `None` for a cancel.
#[cfg(test)]
pub(crate) fn choose_in_test(answer: Option<PathBuf>) {
    CHOSEN_IN_TEST.with(|c| *c.borrow_mut() = Some(answer));
}

/// The last answer given in a test: the kind, whether Move was chosen,
/// and the folder picked.
#[cfg(test)]
pub(crate) fn last_answer_in_test() -> Option<(Kind, bool, PathBuf)> {
    ANSWER_IN_TEST.with(|a| a.borrow().clone())
}

/// The last Use default clicked in a test: its kind and the default
/// folder it named, if this machine has one.
#[cfg(test)]
pub(crate) fn last_default_in_test() -> Option<(Kind, Option<PathBuf>)> {
    DEFAULT_IN_TEST.with(|d| d.borrow().clone())
}

/// Clear what a test's picks and answers left.
#[cfg(test)]
pub(crate) fn forget_for_test() {
    CHOSEN_IN_TEST.with(|c| *c.borrow_mut() = None);
    ANSWER_IN_TEST.with(|a| *a.borrow_mut() = None);
    DEFAULT_IN_TEST.with(|d| *d.borrow_mut() = None);
    ASKED.with(|a| *a.borrow_mut() = None);
    NOTE.with(|n| *n.borrow_mut() = None);
    MOVING.with(|m| m.set(false));
}

#[cfg(test)]
mod tests {
    use super::*;
    use greycard_core::testing::Scratch;

    #[test]
    fn leaving_settings_keeps_a_copy_of_the_settings_file_in_the_new_folder() {
        let scratch = Scratch::new("folders-carry-settings");
        let old = scratch.path().join("old");
        let new = scratch.path().join("new");
        std::fs::create_dir_all(&old).unwrap();
        let old_file = old.join("settings.json");
        let new_file = new.join("settings.json");
        std::fs::write(&old_file, "{\"language\":\"zh_TW\"}").unwrap();
        carry_settings(&old_file, &new_file).unwrap();
        assert!(old_file.exists());
        assert_eq!(
            std::fs::read_to_string(&new_file).unwrap(),
            "{\"language\":\"zh_TW\"}"
        );
        // A settings file already in the new folder is not overwritten.
        std::fs::write(&new_file, "{}").unwrap();
        carry_settings(&old_file, &new_file).unwrap();
        assert_eq!(std::fs::read_to_string(&new_file).unwrap(), "{}");
    }
}
