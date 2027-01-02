//! Where greycard keeps its own files: four folders, each chosen or the
//! platform's default. Settings holds the preferences and the presets,
//! Library the index and its roots, Caches the thumbnails, models and
//! other downloads, and Log the logs.
//!
//! A folder is changed from Settings > About. The editor asks whether to
//! move the old folder's files to the new one now: Move closes what holds
//! them open, moves them ([`move_entries`]) and records the new folder in
//! `folders.json`, in the default settings folder; a file outside the
//! folders it names, so moving Settings itself does not move it. Leave
//! them records the new folder and leaves the old files where they are.
//!
//! A move first checks the destination for every entry it would carry:
//! if any is already there, nothing moves. An entry is renamed where it
//! can be, and copied and then removed across drives. If a move fails
//! partway, what moved goes back and the old folder stays the choice.
//! The log folder holds nothing but logs, so all of it moves.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

/// The file of chosen folders, in the default settings folder.
pub const FILE: &str = "folders.json";

/// One of the four folders greycard keeps its files in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Settings,
    Library,
    Caches,
    Log,
}

impl Kind {
    /// All four, in the About rows' order.
    pub const ALL: [Kind; 4] = [Kind::Settings, Kind::Library, Kind::Caches, Kind::Log];

    /// The name the file and the log know it by.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Settings => "settings",
            Kind::Library => "library",
            Kind::Caches => "caches",
            Kind::Log => "log",
        }
    }

    /// Its row in Settings > About: 0 settings, 1 library, 2 caches,
    /// 3 log.
    pub fn row(self) -> usize {
        match self {
            Kind::Settings => 0,
            Kind::Library => 1,
            Kind::Caches => 2,
            Kind::Log => 3,
        }
    }

    /// The kind a row of Settings > About names, none past the four.
    pub fn from_row(row: usize) -> Option<Kind> {
        Kind::ALL.get(row).copied()
    }
}

/// The platform's settings folder, before a choice: `XDG_CONFIG_HOME`
/// when set to an absolute path, then the platform's configuration
/// folder, under `greycard`.
fn default_settings_dir() -> Option<PathBuf> {
    xdg_or("XDG_CONFIG_HOME", dirs::config_dir).map(|b| b.join("greycard"))
}

/// The library's default folder: `XDG_DATA_HOME` when set to an
/// absolute path, then the platform's local data folder, under
/// `greycard`.
fn default_library_dir() -> Option<PathBuf> {
    xdg_or("XDG_DATA_HOME", dirs::data_local_dir).map(|b| b.join("greycard"))
}

/// The caches' default folder: `XDG_CACHE_HOME` when set to an
/// absolute path, then the platform's cache folder, under `greycard`.
fn default_caches_dir() -> Option<PathBuf> {
    xdg_or("XDG_CACHE_HOME", dirs::cache_dir).map(|b| b.join("greycard"))
}

/// The log's default folder: `XDG_STATE_HOME` when it is set to an
/// absolute path, else the platform's place for logs:
/// `~/Library/Logs/greycard` on macOS, `~/.local/state/greycard` on
/// Linux, `%LOCALAPPDATA%\greycard\logs` on Windows.
fn default_log_dir() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        return Some(p.join("greycard"));
    }
    if cfg!(target_os = "macos") {
        Some(
            dirs::home_dir()?
                .join("Library")
                .join("Logs")
                .join("greycard"),
        )
    } else if cfg!(windows) {
        Some(dirs::data_local_dir()?.join("greycard").join("logs"))
    } else {
        Some(dirs::state_dir()?.join("greycard"))
    }
}

/// The looks' and profiles' default base: `XDG_DATA_HOME` when set to an
/// absolute path, then the platform's data folder (roaming on Windows),
/// under `greycard`.
fn shared_data_dir() -> Option<PathBuf> {
    xdg_or("XDG_DATA_HOME", dirs::data_dir).map(|b| b.join("greycard"))
}

fn xdg_or(var: &str, platform: fn() -> Option<PathBuf>) -> Option<PathBuf> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(platform)
}

/// The default folder of `kind`, with no choice made in Settings.
pub fn default_dir(kind: Kind) -> Option<PathBuf> {
    match kind {
        Kind::Settings => default_settings_dir(),
        Kind::Library => default_library_dir(),
        Kind::Caches => default_caches_dir(),
        Kind::Log => default_log_dir(),
    }
}

/// Where `kind` is kept in this run: the chosen folder, or the default.
pub fn dir(kind: Kind) -> Option<PathBuf> {
    read_location()
        .chosen(kind)
        .map(Path::to_path_buf)
        .or_else(|| default_dir(kind))
}

/// Where looks are kept: with Settings on Windows, where `%APPDATA%`
/// held them before folders could be chosen, and with Library
/// elsewhere, where the two share one folder.
pub fn looks_dir() -> Option<PathBuf> {
    extra_dir("looks")
}

/// Where camera and render profiles are kept, beside looks.
pub fn profiles_dir() -> Option<PathBuf> {
    extra_dir("profiles")
}

fn extra_dir(name: &str) -> Option<PathBuf> {
    let base = if cfg!(windows) {
        Kind::Settings
    } else {
        Kind::Library
    };
    if let Some(chosen) = read_location().chosen(base) {
        return Some(chosen.join(name));
    }
    Some(shared_data_dir()?.join(name))
}

/// What `folders.json` holds: the chosen folder of each kind, where
/// one was chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Location {
    #[serde(skip_serializing_if = "Option::is_none")]
    settings: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    library: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    caches: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    log: Option<PathBuf>,
}

impl Location {
    /// The folder chosen for `kind`, none while it is the default.
    pub fn chosen(&self, kind: Kind) -> Option<&Path> {
        match kind {
            Kind::Settings => self.settings.as_deref(),
            Kind::Library => self.library.as_deref(),
            Kind::Caches => self.caches.as_deref(),
            Kind::Log => self.log.as_deref(),
        }
    }

    pub fn set_chosen(&mut self, kind: Kind, dir: Option<PathBuf>) {
        match kind {
            Kind::Settings => self.settings = dir,
            Kind::Library => self.library = dir,
            Kind::Caches => self.caches = dir,
            Kind::Log => self.log = dir,
        }
    }

    /// The choices that name no absolute folder are dropped, and `true` is
    /// returned when any was.
    fn keep_absolute(&mut self) -> bool {
        let mut dropped = false;
        for kind in Kind::ALL {
            if self.chosen(kind).is_some_and(|p| !p.is_absolute()) {
                self.set_chosen(kind, None);
                dropped = true;
            }
        }
        dropped
    }

    /// The file at `path`, as read: none when it is not there, the
    /// defaults and a warning for the log when it will not read.
    pub fn read(path: &Path) -> (Location, Option<String>) {
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Location::default(), None),
            Err(e) => {
                return (
                    Location::default(),
                    Some(format!(
                        "folders {}: {e}; the default folders are used",
                        path.display()
                    )),
                );
            }
        };
        match serde_json::from_slice::<Location>(&bytes) {
            Ok(mut loc) => {
                let warning = loc.keep_absolute().then(|| {
                    format!(
                        "folders {}: a folder that is not an absolute path was ignored",
                        path.display()
                    )
                });
                (loc, warning)
            }
            Err(e) => (
                Location::default(),
                Some(format!(
                    "folders {}: {e}; the default folders are used",
                    path.display()
                )),
            ),
        }
    }

    /// Write the file at `path`: a temporary file beside it, flushed,
    /// then renamed over it, so a stopped write leaves the old file.
    pub fn write(&self, path: &Path) -> io::Result<()> {
        let mut json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        json.push(b'\n');
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| FILE.to_string());
        let tmp = path.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
        let written = (|| {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(&json)?;
            let _ = file.sync_all();
            drop(file);
            fs::rename(&tmp, path)
        })();
        if written.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        written
    }
}

static LOCATION: RwLock<Location> = RwLock::new(Location {
    settings: None,
    library: None,
    caches: None,
    log: None,
});

fn read_location() -> Location {
    LOCATION.read().unwrap_or_else(|e| e.into_inner()).clone()
}

fn write_location(loc: Location) {
    *LOCATION.write().unwrap_or_else(|e| e.into_inner()) = loc;
}

/// Where `folders.json` is: in the default settings folder, whatever
/// Settings was changed to.
pub fn location_path() -> Option<PathBuf> {
    default_settings_dir().map(|d| d.join(FILE))
}

/// What this run holds: the folders chosen before it started.
pub fn location() -> Location {
    read_location()
}

/// Read the chosen folders at a start, before anything reads a folder; a
/// warning for the log when the file would not read.
pub fn load() -> Option<String> {
    let path = location_path()?;
    let (loc, warning) = Location::read(&path);
    write_location(loc);
    warning
}

/// Make `dir` the chosen folder of `kind` (`None` for the default) in
/// this run and in `folders.json`. The folder must be absolute. The
/// choice is written before this run uses it: when the file will not
/// write, the old folder stays the choice.
pub fn set_chosen(kind: Kind, dir: Option<PathBuf>) -> io::Result<()> {
    if let Some(d) = &dir
        && !d.is_absolute()
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the folder is not an absolute path",
        ));
    }
    let path =
        location_path().ok_or_else(|| io::Error::other("no settings folder on this machine"))?;
    let mut loc = read_location();
    if loc.chosen(kind) == dir.as_deref() {
        return Ok(());
    }
    loc.set_chosen(kind, dir);
    loc.write(&path)?;
    write_location(loc);
    Ok(())
}

/// Whether two folders are the same: the same path, or two paths the
/// file system resolves to one (a link, a bind mount, a case-blind file
/// system). A part not made yet is added as written under its resolved
/// parent.
pub fn same_folder(a: &Path, b: &Path) -> bool {
    resolved(a) == resolved(b)
}

/// Whether two folders overlap: the same folder, one inside the other,
/// or one holding the other. The part of each path that is there is
/// compared as the file system resolves it (a link, a short name, a
/// case-blind file system); a part not made yet is added as written
/// under its resolved parent.
pub fn overlap(a: &Path, b: &Path) -> bool {
    let (a, b) = (resolved(a), resolved(b));
    a == b || a.starts_with(&b) || b.starts_with(&a)
}

/// The path as the file system resolves it: the longest part of it that
/// is there is canonicalized, and the rest is added as written.
fn resolved(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut here = path;
    loop {
        if let Ok(mut done) = dunce::canonicalize(here) {
            for part in rest.iter().rev() {
                done.push(part);
            }
            return done;
        }
        match here.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => {
                if let Some(name) = here.file_name() {
                    rest.push(name.to_os_string());
                }
                here = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// What a kind keeps under its folder.
enum Entries {
    /// These top-level names, when they are there, and any top-level name
    /// starting with one of these prefixes; anything else in the folder is
    /// left alone.
    Named {
        names: &'static [&'static str],
        prefixes: &'static [&'static str],
    },
    /// Everything in the folder.
    All,
}

fn entries(kind: Kind) -> Entries {
    match kind {
        // `folders.json` is never here: it sits in the default settings
        // folder, and moving Settings must not move it. The session's
        // crash note and its lock stay too: a note moved while the editor
        // runs would make the next launch skip the frame it names.
        Kind::Settings => Entries::Named {
            names: if cfg!(windows) {
                &[
                    "settings.json",
                    "settings.json.bad",
                    "install-id",
                    "export-queue.json",
                    "filter-presets.json",
                    "filter-presets.json.bad",
                    "presets",
                    "looks",
                    "profiles",
                ]
            } else {
                &[
                    "settings.json",
                    "settings.json.bad",
                    "install-id",
                    "export-queue.json",
                    "filter-presets.json",
                    "filter-presets.json.bad",
                    "presets",
                ]
            },
            prefixes: &["export-queue.json.unread"],
        },
        // The index and the files beside it, made by the library and the
        // editor's archive and carrier.
        Kind::Library => Entries::Named {
            names: if cfg!(windows) {
                &[
                    "library.sqlite",
                    "library.sqlite-wal",
                    "library.sqlite-shm",
                    "library.sqlite-journal",
                    "roots.json",
                    "roots.json.unreadable",
                    "collections",
                    "archive-queue.json",
                    "archive-queue.json.unreadable",
                    "import-sequences",
                ]
            } else {
                &[
                    "library.sqlite",
                    "library.sqlite-wal",
                    "library.sqlite-shm",
                    "library.sqlite-journal",
                    "roots.json",
                    "roots.json.unreadable",
                    "collections",
                    "archive-queue.json",
                    "archive-queue.json.unreadable",
                    "import-sequences",
                    "looks",
                    "profiles",
                ]
            },
            prefixes: &[],
        },
        // Every folder greycard keeps under the caches: its thumbnails
        // and the downloads for models, masks, denoise, lensfun, film,
        // Core ML, display profiles, and the GPU marker.
        Kind::Caches => Entries::Named {
            names: &[
                "thumbs",
                "models",
                "masks",
                "denoise",
                "lensfun",
                "film",
                "coreml",
                "monitors",
                "gpu-setup",
            ],
            prefixes: &[],
        },
        Kind::Log => Entries::All,
    }
}

/// Move what `from` holds of `kind` to `to`, returning the names of the
/// top-level entries moved. Nothing moves if the destination already
/// holds any of them; if a move fails partway, what moved goes back.
pub fn move_entries(kind: Kind, from: &Path, to: &Path) -> Result<Vec<OsString>, String> {
    if from == to {
        return Ok(Vec::new());
    }
    let create = |p: &Path| fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()));
    if !from.exists() {
        create(to)?;
        return Ok(Vec::new());
    }
    let names: Vec<OsString> = match entries(kind) {
        Entries::All => fs::read_dir(from)
            .map_err(|e| format!("{}: {e}", from.display()))?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name())
            .collect(),
        Entries::Named {
            names: list,
            prefixes,
        } => {
            let mut names: Vec<OsString> = list
                .iter()
                .map(OsString::from)
                .filter(|name| from.join(name).exists())
                .collect();
            if !prefixes.is_empty() {
                for entry in fs::read_dir(from).map_err(|e| format!("{}: {e}", from.display()))? {
                    let entry = entry.map_err(|e| format!("{}: {e}", from.display()))?;
                    let name = entry.file_name();
                    let shown = name.to_string_lossy();
                    if prefixes.iter().any(|p| shown.starts_with(p)) && !names.contains(&name) {
                        names.push(name);
                    }
                }
            }
            names
        }
    };
    move_named(from, to, &names)
}

/// Put back exactly the entries `names` that `move_entries` moved from
/// `from` to `to`, without touching any other files in `from`.
pub fn move_back(from: &Path, to: &Path, names: &[OsString]) -> Result<(), String> {
    if from == to {
        return Ok(());
    }
    move_named(from, to, names).map(drop)
}

fn move_named(from: &Path, to: &Path, names: &[OsString]) -> Result<Vec<OsString>, String> {
    let create = |p: &Path| fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()));
    create(to)?;
    if names.is_empty() {
        return Ok(Vec::new());
    }
    for name in names {
        let dst = to.join(name);
        if fs::symlink_metadata(&dst).is_ok() {
            return Err(format!("{} is already there", dst.display()));
        }
    }
    let mut done: Vec<OsString> = Vec::new();
    for name in names {
        match move_entry(&from.join(name), &to.join(name)) {
            Ok(()) => done.push(name.clone()),
            Err(e) => {
                let mut stuck = Vec::new();
                for name in done.iter().rev() {
                    if let Err(r) = move_entry(&to.join(name), &from.join(name)) {
                        stuck.push(format!("{}: {r}", name.to_string_lossy()));
                    }
                }
                let mut why = format!("{}: {e}", from.join(name).display());
                if !stuck.is_empty() {
                    why.push_str(&format!("; left in {}: {}", to.display(), stuck.join(", ")));
                }
                return Err(why);
            }
        }
    }
    Ok(done)
}

/// Move one file or folder, by rename, or by a copy and a removal when
/// the destination is on another drive.
fn move_entry(src: &Path, dst: &Path) -> io::Result<()> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            copy_tree(src, dst)?;
            if let Err(e) = remove_any(src) {
                let _ = remove_any(dst);
                return Err(e);
            }
            Ok(())
        }
        Err(e) => Err(e),
    }
}

fn copy_tree(src: &Path, dst: &Path) -> io::Result<()> {
    let copied = copy_into(src, dst);
    if copied.is_err() {
        let _ = remove_any(dst);
    }
    copied
}

fn copy_into(src: &Path, dst: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        fs::create_dir(dst)?;
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy_into(&entry.path(), &dst.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(src, dst).map(|_| ())
    }
}

fn remove_any(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use greycard_core::testing::Scratch;

    fn write(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, text).unwrap();
    }

    #[test]
    fn the_choice_reads_back_what_was_written() {
        let scratch = Scratch::new("folders-location");
        let anchor = scratch.path().join("settings").join(FILE);
        let library = scratch.path().join("data").join("library");
        let settings = scratch.path().join("old").join("settings");
        let mut loc = Location::default();
        loc.set_chosen(Kind::Library, Some(library.clone()));
        loc.set_chosen(Kind::Settings, Some(settings.clone()));
        loc.write(&anchor).unwrap();
        let (read, warning) = Location::read(&anchor);
        assert_eq!(warning, None);
        assert_eq!(read, loc);
        assert_eq!(read.chosen(Kind::Settings), Some(settings.as_path()));
        assert_eq!(read.chosen(Kind::Library), Some(library.as_path()));
        assert_eq!(read.chosen(Kind::Log), None);
    }

    #[test]
    fn a_file_that_will_not_parse_gives_defaults_and_a_warning() {
        let scratch = Scratch::new("folders-bad");
        let path = scratch.path().join(FILE);
        let (loc, warning) = Location::read(&path);
        assert_eq!(loc, Location::default());
        assert_eq!(warning, None);
        write(&path, "{not json");
        let (loc, warning) = Location::read(&path);
        assert_eq!(loc, Location::default());
        assert!(warning.unwrap().contains("the default folders are used"));
    }

    #[test]
    fn a_relative_folder_is_ignored() {
        let scratch = Scratch::new("folders-relative");
        let path = scratch.path().join(FILE);
        let caches = scratch.path().join("caches");
        let json = serde_json::json!({
            "library": "relative/lib",
            "caches": caches,
        });
        write(&path, &json.to_string());
        let (loc, warning) = Location::read(&path);
        assert!(warning.unwrap().contains("not an absolute path"));
        assert_eq!(loc.chosen(Kind::Library), None);
        assert_eq!(loc.chosen(Kind::Caches), Some(caches.as_path()));
    }

    #[test]
    fn overlapping_folders_are_the_same_or_one_inside_the_other() {
        let scratch = Scratch::new("folders-overlap");
        let a = scratch.path().join("a");
        fs::create_dir_all(a.join("inside")).unwrap();
        let inside = a.join("inside");
        assert!(overlap(&a, &a));
        assert!(overlap(&a, &inside));
        assert!(overlap(&inside, &a));
        assert!(!overlap(&a, &scratch.path().join("b")));
        // A folder not made yet keeps its written tail under its
        // resolved parent.
        let b = scratch.path().join("b");
        assert!(!overlap(&a, &b.join("under")));
        assert!(!overlap(&a, &b));
        assert!(overlap(&a, &a.join("not-made-yet")));
        assert!(overlap(&a.join("not-made-yet"), &a));
        // The existing part of a path is resolved even before the last
        // part is made (a link, a short name, or a `..` that is there).
        let tail = a.join("inside").join("..").join("not-made-yet");
        assert!(overlap(&a, &tail));
        assert!(same_folder(&a.join("not-made-yet"), &tail));
        assert!(same_folder(&a, &a));
        assert!(same_folder(&a, &a.join(".")));
        assert!(!same_folder(&a, &inside));
        assert!(same_folder(&b, &b));
    }

    #[test]
    fn a_settings_move_carries_its_files_and_leaves_folders_json() {
        let scratch = Scratch::new("folders-settings-move");
        let old = scratch.path().join("old");
        let new = scratch.path().join("new");
        write(&old.join("settings.json"), "{}");
        write(&old.join("install-id"), "id");
        write(&old.join("presets").join("mine.json"), "{}");
        write(&old.join("looks").join("look.toml"), "");
        write(&old.join("filter-presets.json.bad"), "{}");
        write(&old.join("export-queue.json.unread"), "{}");
        write(&old.join("export-queue.json.unread.2"), "{}");
        write(&old.join("opening"), "a crash note");
        write(&old.join("opening.lock"), "");
        write(&old.join("thumbs").join("x.thumb"), "not ours");
        write(&old.join(FILE), "{}");

        let moved = move_entries(Kind::Settings, &old, &new).unwrap();
        assert_eq!(moved.len(), if cfg!(windows) { 7 } else { 6 });
        assert!(moved.iter().any(|name| name == "settings.json"));
        assert!(new.join("settings.json").exists());
        assert!(new.join("presets").join("mine.json").exists());
        assert!(!old.join("settings.json").exists());
        for name in [
            "filter-presets.json.bad",
            "export-queue.json.unread",
            "export-queue.json.unread.2",
        ] {
            assert!(new.join(name).exists(), "{name}");
            assert!(!old.join(name).exists(), "{name}");
        }
        // Not part of Settings: a cache folder, folders.json, and the
        // session's crash note and lock stay.
        assert!(old.join("thumbs").join("x.thumb").exists());
        assert!(old.join(FILE).exists());
        assert!(old.join("opening").exists());
        assert!(old.join("opening.lock").exists());
        assert!(!new.join("opening").exists());
        // On Windows looks and profiles move with Settings; elsewhere
        // they belong to Library and stay.
        assert_eq!(new.join("looks").join("look.toml").exists(), cfg!(windows));
    }

    #[test]
    fn a_library_move_carries_the_index_roots_collections_and_queues() {
        let scratch = Scratch::new("folders-library-move");
        let old = scratch.path().join("old");
        let new = scratch.path().join("new");
        write(&old.join("library.sqlite"), "db");
        write(&old.join("library.sqlite-wal"), "wal");
        write(&old.join("roots.json"), "{}");
        write(&old.join("collections").join("c.json"), "{}");
        write(&old.join("archive-queue.json"), "{}");
        write(&old.join("archive-queue.json.unreadable"), "{}");
        write(&old.join("import-sequences").join("s.json"), "{}");
        write(&old.join("looks").join("look.toml"), "");
        write(&old.join("profiles").join("p.icc"), "");
        write(&old.join("unrelated.txt"), "left");

        let moved = move_entries(Kind::Library, &old, &new).unwrap();
        assert_eq!(moved.len(), if cfg!(windows) { 7 } else { 9 });
        for name in [
            "library.sqlite",
            "library.sqlite-wal",
            "roots.json",
            "collections",
            "archive-queue.json",
            "archive-queue.json.unreadable",
            "import-sequences",
        ] {
            assert!(new.join(name).exists(), "{name}");
            assert!(!old.join(name).exists(), "{name}");
        }
        assert!(old.join("unrelated.txt").exists());
        assert_eq!(new.join("looks").join("look.toml").exists(), !cfg!(windows));
    }

    #[test]
    fn a_log_move_carries_everything_in_the_folder() {
        let scratch = Scratch::new("folders-log-move");
        let old = scratch.path().join("old");
        let new = scratch.path().join("new");
        write(&old.join("greycard-ui.log"), "one");
        write(&old.join("greycard-ui.log.1"), "two");
        write(&old.join("other.txt"), "three");
        let moved = move_entries(Kind::Log, &old, &new).unwrap();
        assert_eq!(moved.len(), 3);
        assert_eq!(
            fs::read_to_string(new.join("greycard-ui.log")).unwrap(),
            "one"
        );
        assert!(new.join("greycard-ui.log.1").exists());
        assert!(new.join("other.txt").exists());
        assert!(!old.join("greycard-ui.log").exists());
    }

    #[test]
    fn a_log_move_back_leaves_the_new_folder_s_other_files_alone() {
        let scratch = Scratch::new("folders-log-back");
        let old = scratch.path().join("old");
        let new = scratch.path().join("new");
        write(&old.join("greycard-ui.log"), "one");
        write(&old.join("greycard-ui.log.1"), "two");
        write(&new.join("kept.txt"), "not ours");
        let moved = move_entries(Kind::Log, &old, &new).unwrap();
        assert_eq!(moved.len(), 2);
        move_back(&new, &old, &moved).unwrap();
        assert!(old.join("greycard-ui.log").exists());
        assert!(old.join("greycard-ui.log.1").exists());
        assert!(!new.join("greycard-ui.log").exists());
        assert!(new.join("kept.txt").exists());
        assert!(!old.join("kept.txt").exists());
    }

    #[test]
    fn a_caches_move_carries_only_the_named_folders() {
        let scratch = Scratch::new("folders-caches-move");
        let old = scratch.path().join("old");
        let new = scratch.path().join("new");
        write(&old.join("thumbs").join("a.thumb"), "thumb");
        write(&old.join("models").join("m.onnx"), "model");
        write(&old.join("other").join("x.bin"), "not ours");
        let moved = move_entries(Kind::Caches, &old, &new).unwrap();
        assert_eq!(moved.len(), 2);
        assert!(new.join("thumbs").join("a.thumb").exists());
        assert!(new.join("models").join("m.onnx").exists());
        assert!(old.join("other").join("x.bin").exists());
        assert!(!new.join("other").exists());
    }

    #[test]
    fn a_folder_that_is_not_there_moves_no_files() {
        let scratch = Scratch::new("folders-missing-source");
        let old = scratch.path().join("old");
        let new = scratch.path().join("new");
        assert!(move_entries(Kind::Caches, &old, &new).unwrap().is_empty());
        assert!(new.is_dir());
    }

    #[test]
    fn a_folder_already_holding_an_entry_stops_the_whole_move() {
        let scratch = Scratch::new("folders-conflict");
        let old = scratch.path().join("old");
        let new = scratch.path().join("new");
        write(&old.join("library.sqlite"), "old db");
        write(&old.join("roots.json"), "old roots");
        write(&new.join("roots.json"), "new roots");
        let why = move_entries(Kind::Library, &old, &new).unwrap_err();
        assert!(why.contains("already there"), "{why}");
        // Nothing moved.
        assert!(old.join("library.sqlite").exists());
        assert!(old.join("roots.json").exists());
        assert!(!new.join("library.sqlite").exists());
        assert_eq!(
            fs::read_to_string(new.join("roots.json")).unwrap(),
            "new roots"
        );
    }

    #[test]
    fn a_write_that_fails_leaves_the_old_file_and_no_temporary() {
        let scratch = Scratch::new("folders-bad-write");
        // `anchor` is a folder, not a file, so the rename cannot replace it.
        let anchor = scratch.path().join("anchor");
        fs::create_dir_all(&anchor).unwrap();
        let loc = Location::default();
        assert!(loc.write(&anchor).is_err());
        let left: Vec<String> = fs::read_dir(scratch.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left, ["anchor"]);
    }

    #[test]
    fn a_move_of_a_folder_not_on_the_same_drive_like_call_still_copies() {
        let scratch = Scratch::new("folders-copy");
        let src = scratch.path().join("src");
        let dst = scratch.path().join("dst");
        write(&src.join("a").join("one.txt"), "one");
        write(&src.join("a").join("b").join("two.txt"), "two");
        write(&src.join("file.txt"), "file");
        copy_tree(&src, &dst).unwrap();
        assert_eq!(fs::read_to_string(dst.join("file.txt")).unwrap(), "file");
        assert_eq!(
            fs::read_to_string(dst.join("a").join("b").join("two.txt")).unwrap(),
            "two"
        );
        // A copy that fails leaves no half copy behind.
        let failed = scratch.path().join("failed");
        let missing = scratch.path().join("missing");
        assert!(copy_tree(&missing, &failed).is_err());
        assert!(!failed.exists());
    }

    #[test]
    fn rows_map_to_the_four_kinds() {
        for kind in Kind::ALL {
            assert_eq!(Kind::from_row(kind.row()), Some(kind));
        }
        assert_eq!(Kind::from_row(4), None);
    }
}
