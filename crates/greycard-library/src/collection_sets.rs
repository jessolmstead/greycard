//! The sets a collection sits in (`Collection::set`, a slash path such
//! as `Clients/2026`) read as a tree.
//!
//! A set is grouping only. It has no file of its own: one that holds
//! a collection or a smart collection, at any depth, is there because
//! their paths name it, so the collection files stay as they always
//! were, and a name typed with slashes in an older build shows up in its
//! sets as it is. A set with nothing in it is named in [`KEPT_FILE`],
//! one path a line, beside `recent.txt`; that list is kept to the least
//! that says it, so a set that has something in it, or an empty one
//! with another empty one named inside it, has no line.
//!
//! A set stays until it is deleted: a collection moved out of the last
//! set that held it leaves the set empty rather than gone.

use std::collections::BTreeSet;
use std::path::Path;

use crate::collections::write_atomic;

/// The file in the collections folder naming the sets that hold
/// nothing. Its name has neither end a collection's file has, so
/// `read_folder` passes it over.
pub const KEPT_FILE: &str = "sets.txt";

/// The most bytes a [`KEPT_FILE`] is read or written at.
const MOST: u64 = 1024 * 1024;

/// The most sets deep a path is drawn. A collection's file can come
/// with somebody else's archive, and a path of a million slashes in one
/// would otherwise be a million sets. Eight is 96 px of indent in the
/// pane, which leaves a name some room.
pub const DEEPEST: usize = 8;

/// A set path as kept in a file, cleaned to be drawn: pieces trimmed,
/// empty ones gone, joined by single slashes. `" Clients//2026 /"` is
/// `Clients/2026`; a path of nothing is the top level, `""`. Pieces past
/// [`DEEPEST`] are left off, so a collection deeper than that is drawn
/// in the last set kept; never written back for that reason.
pub fn clean(path: &str) -> String {
    pieces(path).take(DEEPEST).collect::<Vec<_>>().join("/")
}

/// [`clean`] with every piece kept: the path as it is written back.
pub fn whole(path: &str) -> String {
    pieces(path).collect::<Vec<_>>().join("/")
}

fn pieces(path: &str) -> impl Iterator<Item = &str> {
    path.split('/').map(str::trim).filter(|p| !p.is_empty())
}

/// Whether `path` is deeper than the sets are drawn.
pub fn too_deep(path: &str) -> bool {
    pieces(path).nth(DEEPEST).is_some()
}

/// The set `path` is in: `""` for one at the top level.
pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(p, _)| p)
}

/// The last piece of `path`: the set's own name.
pub fn leaf(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, l)| l)
}

/// `name` inside the set `path`, `""` the top level.
pub fn join(path: &str, name: &str) -> String {
    match (path.is_empty(), name.is_empty()) {
        (true, _) => name.to_string(),
        (_, true) => path.to_string(),
        _ => format!("{path}/{name}"),
    }
}

/// Whether the set `set` is the set `path` or inside it, at any
/// depth. Every set is within the top level.
pub fn within(set: &str, path: &str) -> bool {
    path.is_empty()
        || set == path
        || (set.len() > path.len() && set.starts_with(path) && set.as_bytes()[path.len()] == b'/')
}

/// `set` with the set `from` renamed to `to`: the set itself, or
/// one under it, with its start rewritten. None for a set outside it.
pub fn renamed(set: &str, from: &str, to: &str) -> Option<String> {
    if from.is_empty() || !within(set, from) {
        return None;
    }
    Some(join(to, set[from.len()..].trim_start_matches('/')))
}

/// `set` with the set `path` taken out of it, what it held moved
/// up a level: the set's own contents into its parent, a set
/// under it into the parent under the same name. None for a set
/// outside it.
pub fn lifted(set: &str, path: &str) -> Option<String> {
    if path.is_empty() || !within(set, path) {
        return None;
    }
    Some(join(
        parent(path),
        set[path.len()..].trim_start_matches('/'),
    ))
}

/// Every set that `paths` name: each one and each set it is in, the
/// top level left out.
pub fn sets_of<'a>(paths: impl IntoIterator<Item = &'a str>) -> BTreeSet<&'a str> {
    let mut out = BTreeSet::new();
    for path in paths {
        let mut at = path;
        while !at.is_empty() && out.insert(at) {
            at = parent(at);
        }
    }
    out
}

/// The sets to keep in [`KEPT_FILE`] so that `all` lasts, when `used`
/// are the sets the collections are in: those with nothing in them, less
/// any that an empty one inside it names already. In order.
pub fn kept_for<'a>(
    all: &BTreeSet<String>,
    used: impl IntoIterator<Item = &'a str>,
) -> Vec<String> {
    let used = sets_of(used);
    let empty: Vec<&str> = all
        .iter()
        .map(String::as_str)
        .filter(|set| !used.contains(set))
        .collect();
    let named: BTreeSet<&str> = empty.iter().map(|set| parent(set)).collect();
    empty
        .into_iter()
        .filter(|set| !named.contains(set))
        .map(str::to_string)
        .collect()
}

/// The sets named in the folder's [`KEPT_FILE`], cleaned and each once;
/// none when there is no file. One too big to be ours is an error, so
/// that it is not read in part and written back short.
pub fn read_kept(dir: &Path) -> std::io::Result<BTreeSet<String>> {
    use std::io::Read;
    let file = match std::fs::File::open(dir.join(KEPT_FILE)) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(MOST + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MOST {
        return Err(std::io::Error::other(format!("over {MOST} bytes")));
    }
    Ok(String::from_utf8_lossy(&bytes)
        .lines()
        .map(clean)
        .filter(|path| !path.is_empty())
        .collect())
}

/// `kept` as the folder's [`KEPT_FILE`], through a part file; the file
/// removed when there is nothing to keep, and the folder made when
/// there is and it is not there yet. A line break in a path, which only
/// a collection's file from elsewhere can hold, goes in as a space, so
/// that the set is one line; and a list past what is read back is an
/// error, the file left as it was.
pub fn write_kept(dir: &Path, kept: &[String]) -> std::io::Result<()> {
    let file = dir.join(KEPT_FILE);
    if kept.is_empty() {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let mut text = String::new();
    for path in kept {
        text.push_str(&path.replace(['\n', '\r'], " "));
        text.push('\n');
    }
    if text.len() as u64 > MOST {
        return Err(std::io::Error::other(format!("over {MOST} bytes")));
    }
    std::fs::create_dir_all(dir)?;
    write_atomic(&file, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn a_path_is_cleaned_to_single_slashes() {
        assert_eq!(clean(" Clients//2026 /"), "Clients/2026");
        assert_eq!(clean("/"), "");
        assert_eq!(clean(""), "");
    }

    #[test]
    fn parent_leaf_and_join_take_a_path_apart_and_back() {
        assert_eq!(parent("A/B/C"), "A/B");
        assert_eq!(parent("A"), "");
        assert_eq!(leaf("A/B/C"), "C");
        assert_eq!(leaf("A"), "A");
        assert_eq!(join("", "A"), "A");
        assert_eq!(join("A", ""), "A");
        assert_eq!(join("A/B", "C"), "A/B/C");
    }

    #[test]
    fn within_is_the_set_or_under_it_and_not_a_name_that_starts_alike() {
        assert!(within("A", "A"));
        assert!(within("A/B/C", "A"));
        assert!(within("A/B", ""));
        assert!(!within("AB", "A"));
        assert!(!within("A", "A/B"));
        assert!(!within("", "A"));
    }

    #[test]
    fn renaming_a_set_rewrites_it_and_every_set_under_it() {
        assert_eq!(renamed("A", "A", "Z").as_deref(), Some("Z"));
        assert_eq!(renamed("A/B/C", "A", "Z/Y").as_deref(), Some("Z/Y/B/C"));
        assert_eq!(renamed("A/B", "A/B", "A/X").as_deref(), Some("A/X"));
        assert_eq!(renamed("AB", "A", "Z"), None);
        assert_eq!(renamed("", "A", "Z"), None);
        // To the top level: what was in it, there.
        assert_eq!(renamed("A/B", "A", "").as_deref(), Some("B"));
    }

    #[test]
    fn deleting_a_set_lifts_what_it_held_one_level() {
        assert_eq!(lifted("A/B", "A/B").as_deref(), Some("A"));
        assert_eq!(lifted("A/B/C/D", "A/B").as_deref(), Some("A/C/D"));
        assert_eq!(lifted("A", "A").as_deref(), Some(""));
        assert_eq!(lifted("A/C", "A").as_deref(), Some("C"));
        assert_eq!(lifted("A/C", "A/B"), None);
    }

    #[test]
    fn the_sets_of_paths_take_in_every_set_they_are_in() {
        let sets = sets_of(["A/B/C", "A/D", "", "E"]);
        assert_eq!(
            sets.into_iter().collect::<Vec<_>>(),
            ["A", "A/B", "A/B/C", "A/D", "E"]
        );
    }

    #[test]
    fn a_path_of_a_million_sets_is_cut_to_the_deepest_drawn() {
        let path = clean(&"a/".repeat(1_000_000));
        assert_eq!(path.split('/').count(), DEEPEST);
        assert_eq!(sets_of([path.as_str()]).len(), DEEPEST);
    }

    #[test]
    fn a_path_deeper_than_is_drawn_is_whole_when_written() {
        let eight = "1/2/3/4/5/6/7/8";
        assert!(!too_deep(eight));
        assert!(too_deep("1/2/3/4/5/6/7/8/9"));
        assert_eq!(clean("1/2//3/4/5/6/7/8/9"), eight);
        assert_eq!(whole("1/2//3/4/5/6/7/8/9"), "1/2/3/4/5/6/7/8/9");
    }

    #[test]
    fn only_empty_sets_no_other_kept_one_names_are_kept() {
        let all = set(&["A", "A/B", "A/B/C", "D", "E", "E/F"]);
        // A/B/C holds a collection, so A and A/B need nothing; E/F is
        // empty and says E too; D is empty on its own.
        assert_eq!(kept_for(&all, ["A/B/C"]), ["D", "E/F"]);
        assert!(kept_for(&all, ["A/B/C", "D", "E/F"]).is_empty());
    }

    #[test]
    fn the_kept_file_round_trips_and_goes_when_empty() {
        let dir = Dir(std::env::temp_dir().join(format!(
            "greycard-collection-sets-{}-{}",
            std::process::id(),
            crate::collections::new_id()
        )));
        std::fs::create_dir_all(&dir.0).unwrap();
        let file = dir.0.join(KEPT_FILE);
        assert!(read_kept(&dir.0).unwrap().is_empty());
        write_kept(&dir.0, &["A/B".into(), "C".into()]).unwrap();
        assert_eq!(read_kept(&dir.0).unwrap(), set(&["A/B", "C"]));
        std::fs::write(&file, "A//B\n\n C \nC\n").unwrap();
        assert_eq!(read_kept(&dir.0).unwrap(), set(&["A/B", "C"]));
        write_kept(&dir.0, &[]).unwrap();
        assert!(!file.exists());
        // None to take away is no trouble.
        write_kept(&dir.0, &[]).unwrap();
        // One too big is refused, not read in part.
        std::fs::write(&file, "A\n".repeat(600_000)).unwrap();
        assert!(read_kept(&dir.0).is_err());
        // Nor is one so big written over a good one, and a line break
        // in a name is not two sets.
        write_kept(&dir.0, &["A/B\nC".into(), "D".into()]).unwrap();
        assert!(write_kept(&dir.0, &vec!["x".repeat(1024); 1024]).is_err());
        assert_eq!(read_kept(&dir.0).unwrap(), set(&["A/B C", "D"]));
    }

    /// A scratch folder, removed when the test ends.
    struct Dir(std::path::PathBuf);

    impl Drop for Dir {
        fn drop(&mut self) {
            greycard_core::testing::remove_dir_retry(&self.0);
        }
    }
}
