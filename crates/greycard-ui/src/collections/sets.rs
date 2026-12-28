//! The sets of the collections pane, as the store holds them: built
//! from the collections' paths and the empty ones kept in `sets.txt`
//! (`greycard_library::collection_sets`), made, renamed, and deleted,
//! and a collection moved into one. A set is grouping only: none of
//! this touches a frame, and none of it deletes a collection.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use greycard_library::collection_sets::{
    clean, kept_for, leaf, lifted, parent, read_kept, renamed, sets_of, whole, within, write_kept,
};

use super::{Pair, Reference, Store};

/// A row of the pane's tree, in the order it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    /// A set by its path, at `depth` (0 the top level): whether it is
    /// open, and whether it holds anything to open.
    Set {
        path: String,
        depth: usize,
        open: bool,
        filled: bool,
    },
    /// A collection filled by hand, by its place in `Store::list`.
    Collection { at: usize, depth: usize },
    /// A smart collection, by its place in `Store::smart`.
    Smart { at: usize, depth: usize },
}

impl Store {
    /// The pane's rows: at each level its sets by name, then its
    /// collections, then its smart ones, in the store's order; a set
    /// open (`open`, by path) with its own rows under it.
    pub fn tree(&self, open: &BTreeSet<String>) -> Vec<Node> {
        let mut hand: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, c) in self.list.iter().enumerate() {
            hand.entry(clean(&c.set)).or_default().push(i);
        }
        let mut smart: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, s) in self.smart.iter().enumerate() {
            smart.entry(clean(&s.set)).or_default().push(i);
        }
        let paths = hand.keys().chain(smart.keys()).chain(&self.kept);
        let sets = sets_of(paths.map(String::as_str));
        let mut children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for &set in &sets {
            children.entry(parent(set)).or_default().push(set);
        }
        for list in children.values_mut() {
            list.sort_by_key(|set| (leaf(set).to_lowercase(), leaf(set).to_string()));
        }
        let walk = Walk {
            children: &children,
            hand: &hand,
            smart: &smart,
            open,
        };
        let mut out = Vec::new();
        walk.level("", 0, &mut out);
        out
    }

    /// How many frames the hand-filled collections in each set of
    /// `paths` hold, at any depth, a frame in two of them once. One
    /// pass over the collections, each frame put in every set of
    /// `paths` it is under; a smart collection holds none.
    pub fn frames_in<'a>(
        &self,
        paths: impl IntoIterator<Item = &'a str>,
    ) -> HashMap<String, usize> {
        let mut held: HashMap<&str, HashSet<Pair<'_>>> =
            paths.into_iter().map(|p| (p, HashSet::new())).collect();
        for c in &self.list {
            let set = clean(&c.set);
            let mut at = set.as_str();
            while !at.is_empty() {
                if let Some(frames) = held.get_mut(at) {
                    frames.extend(c.refs.iter().map(Reference::pair));
                }
                at = parent(at);
            }
        }
        held.into_iter()
            .map(|(p, frames)| (p.to_string(), frames.len()))
            .collect()
    }

    /// Each collection's and smart collection's set, cleaned, the
    /// hand-filled ones first, in the store's order.
    fn item_sets(&self) -> Vec<String> {
        self.list
            .iter()
            .map(|c| clean(&c.set))
            .chain(self.smart.iter().map(|s| clean(&s.set)))
            .collect()
    }

    /// Every set of the pane: those a collection's path names, and those
    /// kept empty, each with the sets it is in.
    pub fn sets(&self) -> BTreeSet<String> {
        let items = self.item_sets();
        sets_of(items.iter().chain(&self.kept).map(String::as_str))
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// Whether the set `path` holds anything: a collection, a smart
    /// one, or a set.
    pub fn holds_any(&self, path: &str) -> bool {
        self.held_in(path) > 0 || self.sets().iter().any(|s| s != path && within(s, path))
    }

    /// The first set that deleting `path` would move up onto one there
    /// already, by its path there: the two would become one.
    pub fn delete_joins(&self, path: &str) -> Option<String> {
        let sets = self.sets();
        sets.iter()
            .filter(|set| *set != path)
            .filter_map(|set| lifted(set, path))
            .find(|to| sets.contains(to) && !within(to, path))
    }

    /// How many collections and smart collections the set `path` holds,
    /// at any depth.
    pub fn held_in(&self, path: &str) -> usize {
        self.item_sets().iter().filter(|s| within(s, path)).count()
    }

    /// The empty ones among `all` kept, so every set of it lasts. The
    /// file is read afresh: a set another window added to it since is
    /// kept too, and one that window took out goes here as well. A file
    /// that will not read or write is said in the log and left; the
    /// session keeps its sets.
    fn keep_sets(&mut self, mut all: BTreeSet<String>) {
        let disk = match self.dir.as_deref().map(read_kept) {
            Some(Ok(disk)) => Some(disk),
            Some(Err(e)) => {
                tracing::warn!("collections: the empty sets not kept: {e}");
                None
            }
            None => None,
        };
        if let Some(disk) = &disk {
            let theirs = disk.difference(&self.kept_base).map(String::as_str);
            all.extend(sets_of(theirs).into_iter().map(str::to_string));
            for gone in self.kept_base.difference(disk) {
                all.remove(gone);
            }
        }
        let all = sets_of(all.iter().map(String::as_str));
        let all = all.into_iter().map(str::to_string).collect();
        let items = self.item_sets();
        let kept = kept_for(&all, items.iter().map(String::as_str));
        self.kept = kept.iter().cloned().collect();
        let (Some(dir), Some(disk)) = (self.dir.as_deref(), disk) else {
            return;
        };
        if self.kept != disk
            && let Err(e) = write_kept(dir, &kept)
        {
            tracing::warn!("collections: the empty sets not kept: {e}");
            return;
        }
        self.kept_base = self.kept.clone();
    }

    /// The sets there were before a change (`before`, from
    /// [`Store::sets`]) kept, so a collection renamed or deleted out of
    /// the last set that held it leaves the set empty, not gone.
    pub fn keep_after(&mut self, mut before: BTreeSet<String>) {
        before.extend(self.sets());
        self.keep_sets(before);
    }

    /// Each one's set put through `change`, whole however deep it is:
    /// those it gives a new set take it and are written, behind the
    /// window since a set may hold thousands. How many moved.
    fn reset(&mut self, change: impl Fn(&str) -> Option<String>) -> usize {
        let hand = self.list.iter_mut().map(|c| (&c.id, &mut c.set));
        let smart = self.smart.iter_mut().map(|s| (&s.id, &mut s.set));
        let mut moved = Vec::new();
        for (id, set) in hand.chain(smart) {
            if let Some(to) = change(&whole(set)).filter(|to| to != set) {
                *set = to;
                moved.push(id.clone());
            }
        }
        self.sort();
        self.save_behind(&moved);
        moved.len()
    }

    /// A set made at `typed`, a slash path from the top level: its path,
    /// none for a blank one or one that is there already.
    pub fn new_set(&mut self, typed: &str) -> Option<String> {
        let path = clean(typed);
        let mut all = self.sets();
        if path.is_empty() || !all.insert(path.clone()) {
            return None;
        }
        self.keep_sets(all);
        Some(path)
    }

    /// The set `from` renamed to the path `typed`, from the top level:
    /// it and every set in it, and the path of everything they hold,
    /// rewritten. A set that is there already takes it in. How many
    /// collections moved; none when nothing was renamed (a set not
    /// there, a blank path, the same one, or one inside itself).
    pub fn rename_set(&mut self, from: &str, typed: &str) -> Option<usize> {
        let to = clean(typed);
        let before = self.sets();
        if to.is_empty() || within(&to, from) || !before.contains(from) {
            return None;
        }
        let moved = self.reset(|set| renamed(set, from, &to));
        let mut all = moved_sets(&before, |set| renamed(set, from, &to));
        all.insert(to);
        self.keep_sets(all);
        Some(moved)
    }

    /// The set `path` deleted: what it held moved up a level, its sets
    /// with their contents and its collections into the set it was in.
    /// No collection is deleted. How many moved; none for a set not
    /// there.
    pub fn delete_set(&mut self, path: &str) -> Option<usize> {
        let before = self.sets();
        if !before.contains(path) {
            return None;
        }
        let moved = self.reset(|set| lifted(set, path));
        self.keep_sets(moved_sets(&before, |set| lifted(set, path)));
        Some(moved)
    }

    /// Collection or smart collection `id` put in the set `path`, `""`
    /// the top level, its name as it was; the set it left kept, empty or
    /// not. True when it moved.
    pub fn move_to(&mut self, id: &str, path: &str) -> bool {
        let path = clean(path);
        let before = self.sets();
        let hand = self.list.iter_mut().map(|c| (&c.id, &mut c.set));
        let smart = self.smart.iter_mut().map(|s| (&s.id, &mut s.set));
        let Some((_, set)) = hand.chain(smart).find(|(at, _)| *at == id) else {
            return false;
        };
        if clean(set) == path {
            return false;
        }
        *set = path;
        self.sort();
        self.save(id);
        self.keep_after(before);
        true
    }
}

/// The sets `all` after each is put through `change`, one it gives
/// nothing for as it was; the top level is no set. The open sets follow
/// a rename and a delete by this too.
pub fn moved_sets(
    all: &BTreeSet<String>,
    change: impl Fn(&str) -> Option<String>,
) -> BTreeSet<String> {
    all.iter()
        .map(|set| change(set).map_or_else(|| set.clone(), |to| clean(&to)))
        .filter(|set| !set.is_empty())
        .collect()
}

/// What [`Store::tree`] walks.
struct Walk<'a> {
    children: &'a BTreeMap<&'a str, Vec<&'a str>>,
    hand: &'a HashMap<String, Vec<usize>>,
    smart: &'a HashMap<String, Vec<usize>>,
    open: &'a BTreeSet<String>,
}

impl Walk<'_> {
    fn level(&self, set: &str, depth: usize, out: &mut Vec<Node>) {
        for &child in self.children.get(set).into_iter().flatten() {
            let open = self.open.contains(child);
            out.push(Node::Set {
                path: child.to_string(),
                depth,
                open,
                filled: self.children.contains_key(child)
                    || self.hand.contains_key(child)
                    || self.smart.contains_key(child),
            });
            if open {
                self.level(child, depth + 1, out);
            }
        }
        for &at in self.hand.get(set).into_iter().flatten() {
            out.push(Node::Collection { at, depth });
        }
        for &at in self.smart.get(set).into_iter().flatten() {
            out.push(Node::Smart { at, depth });
        }
    }
}

#[cfg(test)]
mod tests;
