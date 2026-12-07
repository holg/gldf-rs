//! What a renderer receives: the nodes that changed since the tree it has.
//! Patches are computed here, so no renderer implements a tree diff.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use super::node::{Node, NodeId};
use super::resource::fnv1a;

/// The changes from one revision of a screen to the next (a snapshot is
/// the patch from nothing).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Patch {
    /// The screen's revision after these changes.
    pub rev: u64,
    /// The highest event `seq` this tree has seen.
    pub ack: u64,
    pub root: NodeId,
    /// New and changed nodes, whole.
    pub changed: Vec<Node>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<NodeId>,
}

impl Patch {
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.removed.is_empty()
    }
}

/// A screen's nodes with their hashes: what the last view produced.
#[derive(Clone, Debug, Default)]
pub struct Table {
    pub root: NodeId,
    pub nodes: Vec<Node>,
    index: HashMap<NodeId, (usize, u64)>,
}

impl Table {
    pub fn new(root: NodeId, nodes: Vec<Node>) -> Self {
        let mut index = HashMap::with_capacity(nodes.len());
        for (i, n) in nodes.iter().enumerate() {
            let hash = fnv1a(&serde_json::to_vec(n).unwrap_or_default());
            index.insert(n.id.clone(), (i, hash));
        }
        Self { root, nodes, index }
    }

    pub fn get(&self, id: &str) -> Option<&Node> {
        self.index.get(id).map(|(i, _)| &self.nodes[*i])
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// What changed from `old` to this table.
    pub fn diff(&self, old: &Table) -> (Vec<Node>, Vec<NodeId>) {
        let changed = self
            .nodes
            .iter()
            .filter(|n| {
                let new_hash = self.index[&n.id].1;
                old.index.get(&n.id).is_none_or(|(_, h)| *h != new_hash)
            })
            .cloned()
            .collect();
        let removed = old
            .nodes
            .iter()
            .filter(|n| !self.index.contains_key(&n.id))
            .map(|n| n.id.clone())
            .collect();
        (changed, removed)
    }

    /// Ids used twice, children that do not exist, nodes nobody reaches:
    /// mistakes of a screen's `view`, for tests.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut seen = HashMap::new();
        for n in &self.nodes {
            if seen.insert(n.id.as_str(), ()).is_some() {
                out.push(format!("id used twice: {}", n.id));
            }
        }
        let mut reached = HashMap::new();
        let mut stack = vec![self.root.as_str()];
        while let Some(id) = stack.pop() {
            if reached.insert(id, ()).is_some() {
                continue;
            }
            match self.get(id) {
                Some(n) => stack.extend(n.children.iter().map(String::as_str)),
                None => out.push(format!("child does not exist: {id}")),
            }
        }
        for n in &self.nodes {
            if !reached.contains_key(n.id.as_str()) {
                out.push(format!("not reachable from the root: {}", n.id));
            }
        }
        out
    }
}
