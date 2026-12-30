//! The collections pane's tree, as the store holds it: the sets the
//! collections' paths name (`greycard_library::collection_sets`), and
//! the collections in each. A set is grouping only, read from those
//! paths and kept nowhere else.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use greycard_library::collection_sets::{clean, leaf, parent, sets_of};

use super::{Pair, Reference, Store};

/// A row of the pane's tree, in the order it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    /// A set by its path, at `depth` (0 the top level), and whether it
    /// is open.
    Set {
        path: String,
        depth: usize,
        open: bool,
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
        let sets = sets_of(hand.keys().chain(smart.keys()).map(String::as_str));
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
