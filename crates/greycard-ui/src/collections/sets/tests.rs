use super::*;
use crate::collections::{Collection, DIR, Smart};
use crate::filter::Saved;
use std::path::PathBuf;

fn scratch(what: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "greycard-collection-sets-{what}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dunce::canonicalize(&dir).unwrap().join(DIR)
}

/// A store over `dir` holding collections named as typed, and smart
/// ones after `|` in the list, each written.
fn store(dir: &std::path::Path, names: &[&str]) -> Store {
    let mut store = Store::load(dir.to_path_buf());
    for typed in names {
        if let Some(smart) = typed.strip_prefix('|') {
            let s = Smart::new(smart, Saved::default(), None);
            let id = s.id.clone();
            store.smart.push(s);
            store.save(&id);
        } else {
            let c = Collection::new(typed);
            let id = c.id.clone();
            store.list.push(c);
            store.save(&id);
        }
    }
    store.sort();
    store
}

fn open(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|p| p.to_string()).collect()
}

/// The tree as words: a set `+path` (open) or `-path` (shut), a
/// collection by its name, a smart one by `*name`, each indented by its
/// depth.
fn drawn(store: &Store, open: &BTreeSet<String>) -> Vec<String> {
    store
        .tree(open)
        .into_iter()
        .map(|n| match n {
            Node::Set { path, depth, open } => {
                format!(
                    "{}{}{path}",
                    "  ".repeat(depth),
                    if open { '+' } else { '-' }
                )
            }
            Node::Collection { at, depth } => {
                format!("{}{}", "  ".repeat(depth), store.list[at].name)
            }
            Node::Smart { at, depth } => {
                format!("{}*{}", "  ".repeat(depth), store.smart[at].name)
            }
        })
        .collect()
}

/// Collection `name`'s frames set to `frames`, hashes with an optional
/// `@version`.
fn holding(store: &mut Store, name: &str, frames: &[&str]) {
    let c = store.list.iter_mut().find(|c| c.name == name).unwrap();
    c.refs = frames
        .iter()
        .map(|f| {
            let (hash, version) = match f.split_once('@') {
                Some((h, v)) => (h, Some(v.to_string())),
                None => (*f, None),
            };
            crate::collections::Reference {
                hash: hash.into(),
                hint: format!("{hash}.ARW"),
                version,
            }
        })
        .collect();
}

#[test]
fn the_tree_is_built_from_the_sets_sets_first_and_open_ones_unfolded() {
    let dir = scratch("tree");
    let s = store(
        &dir,
        &[
            "Loose",
            "Clients/2026/Cover",
            "Clients/Acme",
            "Clients/2025/Old",
            "|Clients/Best",
            "|Everything five",
            "archive/x",
        ],
    );
    // All shut: the top level only, sets by name, case aside.
    assert_eq!(
        drawn(&s, &open(&[])),
        ["-archive", "-Clients", "Loose", "*Everything five"]
    );
    // Clients open, 2026 under it open too; 2025 shut.
    assert_eq!(
        drawn(&s, &open(&["Clients", "Clients/2026"])),
        [
            "-archive",
            "+Clients",
            "  -Clients/2025",
            "  +Clients/2026",
            "    Cover",
            "  Acme",
            "  *Best",
            "Loose",
            "*Everything five",
        ]
    );
    // A set open inside a shut one draws nothing.
    assert_eq!(drawn(&s, &open(&["Clients/2026"]))[1], "-Clients");
}

/// A name with slashes from an older build is in its sets as it is,
/// and its file is not rewritten by being drawn.
#[test]
fn an_older_name_with_slashes_shows_in_its_sets_untouched() {
    let dir = scratch("older");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("abc.json"),
        r#"{"version":1,"name":"Cover","set":"Clients/2026","made":1,"refs":[]}"#,
    )
    .unwrap();
    let before = std::fs::read(dir.join("abc.json")).unwrap();
    let s = Store::load(dir.clone());
    assert_eq!(
        drawn(&s, &open(&["Clients", "Clients/2026"])),
        ["+Clients", "  +Clients/2026", "    Cover"]
    );
    assert_eq!(std::fs::read(dir.join("abc.json")).unwrap(), before);
}

#[test]
fn a_set_totals_the_distinct_frames_of_its_collections_at_any_depth() {
    let dir = scratch("totals");
    let mut s = store(
        &dir,
        &[
            "Clients/2026/Cover",
            "Clients/Acme",
            "Clients/Empty",
            "|Clients/Best",
            "Loose",
            "archive/x",
        ],
    );
    holding(&mut s, "Cover", &["a", "b", "b@v1"]);
    // `a` in both: once in Clients.
    holding(&mut s, "Acme", &["a", "c"]);
    holding(&mut s, "Loose", &["a", "z"]);
    let totals = s.frames_in(["Clients", "Clients/2026", "archive", "Later"]);
    assert_eq!(totals["Clients"], 4);
    assert_eq!(totals["Clients/2026"], 3);
    // Nothing held, or a set none is in: none.
    assert_eq!(totals["archive"], 0);
    assert_eq!(totals["Later"], 0);
    // Only the sets asked for.
    assert_eq!(totals.len(), 4);
    assert!(s.frames_in([]).is_empty());
}

/// A collection named as a set beside it (Clients and the set Clients)
/// lists after the sets, a row of its own.
#[test]
fn a_collection_named_as_a_set_keeps_its_own_row() {
    let dir = scratch("alike");
    let s = store(&dir, &["Clients", "Clients/Acme"]);
    assert_eq!(
        drawn(&s, &open(&["Clients"])),
        ["+Clients", "  Acme", "Clients"]
    );
}

/// A path of a million slashes, as a file from somebody else's archive
/// could hold: drawn in the deepest set there is, its own set as it was.
#[test]
fn a_path_of_a_million_sets_draws_no_deeper_than_the_deepest() {
    use greycard_library::collection_sets::DEEPEST;
    let mut s = Store::default();
    let mut c = Collection::new("Cover");
    c.set = "a/".repeat(1_000_000);
    s.list.push(c);
    let all: BTreeSet<String> = (1..=DEEPEST).map(|n| vec!["a"; n].join("/")).collect();
    let rows = s.tree(&all);
    assert_eq!(rows.len(), DEEPEST + 1);
    assert_eq!(
        rows.last(),
        Some(&Node::Collection {
            at: 0,
            depth: DEEPEST
        })
    );
    assert_eq!(s.list[0].set.len(), 2_000_000);
}
