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

/// The tree as words: a set `+path` (open), `-path` (shut), or `.path`
/// (nothing in it), a collection by its name, a smart one by `*name`, each indented by its
/// depth.
fn drawn(store: &Store, open: &BTreeSet<String>) -> Vec<String> {
    store
        .tree(open)
        .into_iter()
        .map(|n| match n {
            Node::Set {
                path,
                depth,
                open,
                filled,
            } => {
                let mark = match (filled, open) {
                    (false, _) => '.',
                    (_, true) => '+',
                    _ => '-',
                };
                format!("{}{mark}{path}", "  ".repeat(depth))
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

fn set_of(store: &Store, name: &str) -> String {
    store
        .list
        .iter()
        .find(|c| c.name == name)
        .map(|c| c.set.clone())
        .or_else(|| {
            store
                .smart
                .iter()
                .find(|s| s.name == name)
                .map(|s| s.set.clone())
        })
        .unwrap()
}

/// The files of a set renamed or deleted, all written.
fn written(store: &mut Store) {
    assert!(store.finish_writes(std::time::Duration::from_secs(60)));
}

fn kept(store: &Store) -> Vec<&str> {
    store.kept.iter().map(String::as_str).collect()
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

#[test]
fn an_empty_set_is_kept_on_disk_and_read_back() {
    let dir = scratch("empty");
    let mut s = store(&dir, &["Clients/Acme"]);
    assert_eq!(s.new_set(" Later / Plans "), Some("Later/Plans".into()));
    // There already: none.
    assert_eq!(s.new_set("Clients"), None);
    assert_eq!(s.new_set(" / "), None);
    assert_eq!(kept(&s), ["Later/Plans"]);
    let again = Store::load(dir.clone());
    assert_eq!(
        drawn(&again, &open(&["Later"])),
        ["-Clients", "+Later", "  .Later/Plans"]
    );
    // Filled, it needs no line; emptied again, it keeps its place.
    let mut s = again;
    let id = s.list[0].id.clone();
    assert!(s.move_to(&id, "Later/Plans"));
    assert_eq!(kept(&s), ["Clients"]);
    assert!(s.move_to(&id, ""));
    assert_eq!(kept(&s), ["Clients", "Later/Plans"]);
    assert_eq!(
        drawn(&Store::load(dir), &open(&[])),
        [".Clients", "-Later", "Acme"]
    );
}

#[test]
fn renaming_a_set_rewrites_every_set_under_it_nested_and_smart() {
    let dir = scratch("rename");
    let mut s = store(
        &dir,
        &[
            "Clients/Acme",
            "Clients/2026/Cover",
            "Clients/2026/deep/Inner",
            "|Clients/2026/Smart",
            "Clientsville/Other",
            "Loose",
        ],
    );
    assert_eq!(
        s.new_set("Clients/2026/Empty"),
        Some("Clients/2026/Empty".into())
    );
    assert_eq!(s.rename_set("Clients/2026", "Work/Y2026"), Some(3));
    assert_eq!(set_of(&s, "Cover"), "Work/Y2026");
    assert_eq!(set_of(&s, "Inner"), "Work/Y2026/deep");
    assert_eq!(set_of(&s, "Smart"), "Work/Y2026");
    assert_eq!(set_of(&s, "Acme"), "Clients");
    // A set named alike is not under it.
    assert_eq!(set_of(&s, "Other"), "Clientsville");
    assert_eq!(set_of(&s, "Loose"), "");
    assert_eq!(kept(&s), ["Work/Y2026/Empty"]);
    // On disk as well.
    written(&mut s);
    let again = Store::load(dir);
    assert_eq!(set_of(&again, "Inner"), "Work/Y2026/deep");
    assert_eq!(set_of(&again, "Smart"), "Work/Y2026");
    assert!(again.sets().contains("Work/Y2026/Empty"));
    // Refused: not there, blank, the same.
    let mut s = again;
    assert_eq!(s.rename_set("Nowhere", "X"), None);
    assert_eq!(s.rename_set("Work", " "), None);
    assert_eq!(s.rename_set("Work", "Work"), None);
    // Nor inside itself.
    assert_eq!(s.rename_set("Work", "Work/Inner"), None);
    // Holding only a set is holding something.
    assert!(s.holds_any("Work"));
    s.new_set("Shell/Only").unwrap();
    assert_eq!(s.held_in("Shell"), 0);
    assert!(s.holds_any("Shell"));
    assert!(!s.holds_any("Shell/Only"));
}

/// A set in the one deleted, of the name of one a level up, is told of.
#[test]
fn a_delete_that_joins_two_sets_is_known_before() {
    let s = store(
        &scratch("delete-joins"),
        &["A/B/x", "A/C/y", "C/z", "D/A/B/w", "E/E/v"],
    );
    assert_eq!(s.delete_joins("A").as_deref(), Some("C"));
    assert_eq!(s.delete_joins("A/C"), None);
    assert_eq!(s.delete_joins("C"), None);
    assert_eq!(s.delete_joins("D").as_deref(), Some("A"));
    // The set of its own name in it takes its place: nothing joins.
    assert_eq!(s.delete_joins("E"), None);
}

#[test]
fn deleting_a_set_moves_what_it_held_up_a_level_and_deletes_no_collection() {
    let dir = scratch("delete");
    let mut s = store(
        &dir,
        &[
            "A/Top",
            "A/B/Mid",
            "A/B/C/Deep",
            "|A/B/Smart",
            "A/BB/Beside",
        ],
    );
    s.new_set("A/B/Empty").unwrap();
    let count = s.list.len() + s.smart.len();
    assert_eq!(s.held_in("A/B"), 3);
    assert_eq!(s.delete_set("A/B"), Some(3));
    assert_eq!(s.list.len() + s.smart.len(), count);
    assert_eq!(set_of(&s, "Mid"), "A");
    assert_eq!(set_of(&s, "Smart"), "A");
    assert_eq!(set_of(&s, "Deep"), "A/C");
    assert_eq!(set_of(&s, "Beside"), "A/BB");
    assert_eq!(set_of(&s, "Top"), "A");
    assert!(!s.sets().contains("A/B"));
    assert!(s.sets().contains("A/Empty"));
    // A top-level set's contents go to the top level.
    assert_eq!(s.delete_set("A"), Some(5));
    assert_eq!(set_of(&s, "Deep"), "C");
    assert_eq!(set_of(&s, "Top"), "");
    assert_eq!(kept(&s), ["Empty"]);
    written(&mut s);
    let again = Store::load(dir);
    assert_eq!(set_of(&again, "Beside"), "BB");
    assert_eq!(again.list.len() + again.smart.len(), count);
    // An empty set goes with nothing moved; one not there is none.
    let mut s = again;
    assert_eq!(s.delete_set("Empty"), Some(0));
    assert!(s.kept.is_empty());
    assert_eq!(s.delete_set("Empty"), None);
}

#[test]
fn moving_a_collection_changes_its_set_and_keeps_its_name() {
    let dir = scratch("move");
    let mut s = store(&dir, &["Clients/Acme", "|Saved"]);
    let acme = s.list[0].id.clone();
    let saved = s.smart[0].id.clone();
    assert!(s.move_to(&acme, "Archive/2025"));
    assert!(s.move_to(&saved, "Archive"));
    // Where it is already: nothing.
    assert!(!s.move_to(&saved, "Archive"));
    assert!(!s.move_to("no-such-id", "Archive"));
    let again = Store::load(dir);
    assert_eq!(set_of(&again, "Acme"), "Archive/2025");
    assert_eq!(set_of(&again, "Saved"), "Archive");
    // The set it left stays, empty.
    assert!(again.sets().contains("Clients"));
}

#[test]
fn the_open_sets_follow_a_rename_and_a_delete() {
    let o = open(&["A", "A/B", "A/B/C", "AB"]);
    let after_rename = moved_sets(&o, |set| renamed(set, "A/B", "Z"));
    assert_eq!(after_rename, open(&["A", "Z", "Z/C", "AB"]));
    let after_delete = |path: &str| moved_sets(&o, |set| lifted(set, path));
    assert_eq!(after_delete("A/B"), open(&["A", "A/C", "AB"]));
    assert_eq!(after_delete("A"), open(&["B", "B/C", "AB"]));
}

/// A collection deeper than the sets are drawn keeps its whole path when
/// a set it is in is renamed, moved, or deleted.
#[test]
fn a_set_deeper_than_is_drawn_is_rewritten_whole() {
    let dir = scratch("deep");
    let mut s = store(&dir, &["1/2/3/4/5/6/7/8/9/10/Cover"]);
    assert_eq!(s.sets().len(), 8);
    assert_eq!(s.rename_set("1/2", "Two"), Some(1));
    assert_eq!(set_of(&s, "Cover"), "Two/3/4/5/6/7/8/9/10");
    assert_eq!(s.delete_set("Two"), Some(1));
    written(&mut s);
    assert_eq!(set_of(&Store::load(dir), "Cover"), "3/4/5/6/7/8/9/10");
}

/// Two windows on one library: an empty set made or deleted in one is
/// not undone by the next change in the other.
#[test]
fn an_empty_set_another_window_made_or_deleted_is_kept_so() {
    let dir = scratch("windows");
    let mut ours = store(&dir, &["Loose"]);
    ours.new_set("Old").unwrap();
    let mut theirs = Store::load(dir.clone());
    theirs.new_set("Theirs").unwrap();
    theirs.delete_set("Old").unwrap();
    ours.new_set("Ours").unwrap();
    assert_eq!(kept(&ours), ["Ours", "Theirs"]);
    assert_eq!(kept(&Store::load(dir)), ["Ours", "Theirs"]);
}

/// A list of empty sets that will not read is left as it is, not
/// written over; the session has the set it made.
#[test]
fn a_list_of_empty_sets_that_will_not_read_is_left() {
    let dir = scratch("unread");
    let mut s = store(&dir, &["Loose"]);
    let file = dir.join("sets.txt");
    std::fs::create_dir(&file).unwrap();
    s.new_set("Later").unwrap();
    assert!(file.is_dir());
    assert!(s.sets().contains("Later"));
}

/// Forty collections of a set renamed, and while their files are being
/// written one takes a frame, one is deleted, and the set is renamed
/// again: the disk ends as the store is, nothing older over it.
#[test]
fn a_change_made_while_a_set_is_written_stands() {
    let dir = scratch("behind");
    let names: Vec<String> = (0..40).map(|i| format!("Big/c{i:02}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut s = store(&dir, &names);
    let id = |s: &Store, name: &str| s.list.iter().find(|c| c.name == name).unwrap().id.clone();
    let (full, gone) = (id(&s, "c39"), id(&s, "c38"));
    assert_eq!(s.rename_set("Big", "Large"), Some(40));
    let frame = ("aa".to_string(), PathBuf::from("/p/aa.ARW"), None);
    s.collection_mut(&full).unwrap().add(&[frame]);
    s.save(&full);
    assert!(s.delete(&gone));
    assert_eq!(s.rename_set("Large", "Huge"), Some(39));
    written(&mut s);
    let again = Store::load(dir);
    assert_eq!(again.list.len(), 39);
    assert!(again.list.iter().all(|c| c.set == "Huge"));
    assert_eq!(again.collection(&full).unwrap().refs.len(), 1);
    // Its own writes are not taken for another's.
    for (id, stamp) in &again.stamps {
        assert_eq!(s.stamps.get(id), Some(stamp));
    }
}

/// A file another window wrote since is joined, not written over: the
/// frame added there stays, in the set's new name.
#[test]
fn a_set_renamed_keeps_what_another_window_added() {
    let dir = scratch("behind-joined");
    let mut ours = store(&dir, &["Big/x", "Big/y"]);
    let mut theirs = Store::load(dir.clone());
    let x = theirs.list[0].id.clone();
    let frame = ("aa".to_string(), PathBuf::from("/p/aa.ARW"), None);
    theirs.collection_mut(&x).unwrap().add(&[frame]);
    theirs.save(&x);
    assert_eq!(ours.rename_set("Big", "Large"), Some(2));
    written(&mut ours);
    let again = Store::load(dir);
    assert!(again.list.iter().all(|c| c.set == "Large"));
    assert_eq!(again.collection(&x).unwrap().refs.len(), 1);
    assert_eq!(ours.collection(&x).unwrap().refs.len(), 1);
}

/// The writer says when it is done, on its own thread, and what it wrote
/// is known to the store once taken up.
#[test]
fn a_set_written_behind_is_told_of() {
    let mut s = store(&scratch("behind-told"), &["Big/x", "|Big/y"]);
    let (tx, rx) = std::sync::mpsc::channel();
    s.when_written(move || tx.send(()).unwrap());
    let before = s.stamps.clone();
    assert_eq!(s.rename_set("Big", "Large"), Some(2));
    rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap();
    assert_eq!(s.stamps, before);
    s.take_landed();
    assert!(s.stamps.iter().all(|(id, now)| before[id] != *now));
}

/// How long the window waits for a set of a thousand collections, 50
/// frames each. Run by hand: `cargo test -p greycard-ui --lib
/// a_thousand -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn a_thousand_collections_timed() {
    let dir = scratch("timed");
    let mut s = Store::load(dir.clone());
    for i in 0..1000 {
        let mut c = Collection::new(&format!("Big/Collection {i:04}"));
        let frames: Vec<_> = (0..50)
            .map(|n| {
                (
                    format!("{:064x}", i * 50 + n),
                    PathBuf::from(format!("/photos/{i}/{n}.ARW")),
                    None,
                )
            })
            .collect();
        c.add(&frames);
        c.write(&dir).unwrap();
    }
    s = {
        drop(s);
        Store::load(dir.clone())
    };
    let begun = std::time::Instant::now();
    assert_eq!(s.rename_set("Big", "Large"), Some(1000));
    eprintln!("rename: {:?} of the window", begun.elapsed());
    written(&mut s);
    eprintln!("rename: {:?} to the disk", begun.elapsed());
    let begun = std::time::Instant::now();
    assert_eq!(s.delete_set("Large"), Some(1000));
    eprintln!("delete: {:?} of the window", begun.elapsed());
    written(&mut s);
    eprintln!("delete: {:?} to the disk", begun.elapsed());
    greycard_render::testing::remove_dir_retry(dir.parent().unwrap());
}
