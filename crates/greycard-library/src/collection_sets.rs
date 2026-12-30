//! The sets a collection sits in (`Collection::set`, a slash path such
//! as `Clients/2026`) read as a tree.
//!
//! A set is grouping only. It has no file of its own: it is there
//! because the path of a collection or a smart collection names it, so
//! the collection files stay as they always were, and a name typed with
//! slashes in an older build shows up in its sets as it is.

use std::collections::BTreeSet;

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
    path.split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .take(DEEPEST)
        .collect::<Vec<_>>()
        .join("/")
}

/// The set `path` is in: `""` for one at the top level.
pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(p, _)| p)
}

/// The last piece of `path`: the set's own name.
pub fn leaf(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, l)| l)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_cleaned_to_single_slashes() {
        assert_eq!(clean(" Clients//2026 /"), "Clients/2026");
        assert_eq!(clean("/"), "");
        assert_eq!(clean(""), "");
    }

    #[test]
    fn parent_and_leaf_take_a_path_apart() {
        assert_eq!(parent("A/B/C"), "A/B");
        assert_eq!(parent("A"), "");
        assert_eq!(leaf("A/B/C"), "C");
        assert_eq!(leaf("A"), "A");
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
}
