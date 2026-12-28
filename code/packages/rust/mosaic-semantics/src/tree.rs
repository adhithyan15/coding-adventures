//! The tree, and references that cannot silently point somewhere else.
//!
//! ## Generations
//!
//! A node lives in a numbered *slot*. A [`NodeId`] is `(slot, generation)`.
//! The tree's own tag rides along, `(tree, slot, generation)`, so an id from
//! another tree is refused with [`TreeError::ForeignTree`].
//! Removing or replacing a node raises the slot's generation, so every id
//! handed out before is refused with [`TreeError::Stale`].
//!
//! ```text
//!   insert            replace              remove           insert
//!   slot 3 gen 0 ──►  slot 3 gen 1  ──►  slot 3 free  ──►  slot 3 gen 2
//!   id (3,0) live     (3,0) stale        (3,1) stale       (3,1) still stale
//! ```
//!
//! A generation never wraps. A slot that reaches `u32::MAX` is retired and not
//! used again, because wrapping to 0 would revive the oldest ids.
//!
//! The caller chooses each tree's tag and keeps tags distinct; there is no
//! global counter here. UI96 binds an agent grant to one window, so a tree is
//! one window.
//!
//! ## Bounds
//!
//! Every growth is capped by [`Limits`], and no walk recurses, so a deep tree
//! costs heap, never stack. A refused operation leaves the tree unchanged.
//!
//! ## Cycles
//!
//! The parent relation cannot cycle: a child is always newer than the parent
//! it is inserted under, and nodes never move. A `labelled-by` chain is at
//! most one hop, because a label must have a text name of its own.
//! `described-by`, `controls` and `owner` may form loops (two elements may
//! control each other); nothing follows them more than one hop.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::node::sealed::Key;
use crate::node::IntoNode;
use crate::node::{Node, States, Value};
use crate::text::{Name, Text};

/// A generation-tagged reference to a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId {
    tree: u32,
    slot: u32,
    generation: u32,
}

impl NodeId {
    /// Rebuild an id received from outside. It is only a claim: every use is
    /// checked against the tree.
    pub const fn from_parts(tree: u32, slot: u32, generation: u32) -> NodeId {
        NodeId {
            tree,
            slot,
            generation,
        }
    }

    /// `(tree, slot, generation)`.
    pub const fn parts(self) -> (u32, u32, u32) {
        (self.tree, self.slot, self.generation)
    }
}

/// The default cap on levels, the root being 1. It is the resolver's component
/// depth cap. A kit derives its container depth cap from it (UI97 brick 5).
pub const DEFAULT_MAX_DEPTH: u32 = 64;

/// The default cap on live nodes.
pub const DEFAULT_MAX_NODES: u32 = 10_000;

/// Caps on a tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Live nodes.
    pub max_nodes: u32,
    /// Levels, the root being 1.
    pub max_depth: u32,
    /// Bytes of name, description and value text across all live nodes.
    /// Sensitive values are not counted: anyone who can change some other
    /// text could otherwise find a secret's length by probing the budget.
    pub max_text_bytes: usize,
    /// Bytes of each sensitive value, capped on its own.
    pub max_secret_bytes: usize,
    /// Targets of one relation on one node.
    pub max_relations: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_nodes: DEFAULT_MAX_NODES,
            max_depth: DEFAULT_MAX_DEPTH,
            max_text_bytes: 8 * 1024 * 1024,
            max_secret_bytes: 4096,
            max_relations: 64,
        }
    }
}

/// What [`SemanticTree::rename`] did to the ids.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Renamed {
    /// The renamed element's new id.
    pub id: NodeId,
    /// `(old, new)` for every other element that now reads differently.
    pub dependents: Vec<(NodeId, NodeId)>,
}

/// A relationship between two nodes, beyond parent and child.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    /// The target describes the source.
    DescribedBy,
    /// The source controls the target.
    Controls,
    /// The target owns the source (one owner; the latest wins).
    OwnedBy,
}

/// A reference held by a node, for [`SemanticTree::dangling`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reference {
    /// Its `labelled-by` name.
    Name,
    /// A relation.
    Relation(Relation),
}

/// Why the tree refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeError {
    /// The node was removed or replaced since this id was issued.
    Stale,
    /// The tree never issued this id.
    UnknownNode,
    /// The id belongs to a tree with another tag.
    ForeignTree,
    /// There is already a root.
    RootExists,
    /// The node limit is reached.
    TooManyNodes {
        /// The limit.
        limit: u32,
    },
    /// The depth limit is reached.
    TooDeep {
        /// The limit.
        limit: u32,
    },
    /// The text budget would be exceeded.
    TextBudget {
        /// The limit, in bytes.
        limit: usize,
    },
    /// A node has too many targets for one relation.
    TooManyRelations {
        /// The limit.
        limit: usize,
    },
    /// A node cannot label or relate to itself.
    SelfReference,
    /// The label node has no text name of its own.
    LabelTargetUnnamed,
    /// A container or decorative image was to be renamed. It has no name.
    NoName,
    /// A node with no name was given an action, a value or a secret.
    UnnamedActionable,
    /// A sensitive value is longer than its own cap.
    SecretTooLong {
        /// The limit, in bytes.
        limit: usize,
    },
    /// The slot has no generation left to give a replacement. Remove the node,
    /// which retires the slot, and insert a new one.
    GenerationsExhausted,
}

impl fmt::Display for TreeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TreeError::Stale => f.write_str("the node was removed or replaced"),
            TreeError::UnknownNode => f.write_str("no such node"),
            TreeError::ForeignTree => f.write_str("the id belongs to another tree"),
            TreeError::RootExists => f.write_str("the tree already has a root"),
            TreeError::TooManyNodes { limit } => write!(f, "more than {limit} nodes"),
            TreeError::TooDeep { limit } => write!(f, "deeper than {limit} levels"),
            TreeError::TextBudget { limit } => write!(f, "more than {limit} bytes of text"),
            TreeError::TooManyRelations { limit } => write!(f, "more than {limit} relations"),
            TreeError::SelfReference => f.write_str("a node cannot refer to itself"),
            TreeError::LabelTargetUnnamed => f.write_str("the label node has no text name"),
            TreeError::GenerationsExhausted => f.write_str("no generation is left for this slot"),
            TreeError::NoName => f.write_str("a node without a name cannot be renamed"),
            TreeError::UnnamedActionable => f.write_str("a node without a name cannot be operated"),
            TreeError::SecretTooLong { limit } => {
                write!(f, "a sensitive value is longer than {limit} bytes")
            }
        }
    }
}

impl std::error::Error for TreeError {}

#[derive(Debug)]
struct Entry {
    node: Node,
    parent: Option<u32>,
    children: Vec<u32>,
    depth: u32,
    described_by: Vec<NodeId>,
    controls: Vec<NodeId>,
    owner: Option<NodeId>,
}

#[derive(Debug)]
struct Slot {
    /// The generation of the current entry, or of the next one if vacant.
    generation: u32,
    entry: Option<Entry>,
}

/// The semantic tree of one window.
pub struct SemanticTree {
    tag: u32,
    limits: Limits,
    slots: Vec<Slot>,
    free: Vec<u32>,
    root: Option<u32>,
    live: u32,
    text_bytes: usize,
}

/// Counts only. Even the text total would give away the length of a secret.
impl fmt::Debug for SemanticTree {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SemanticTree")
            .field("live", &self.live)
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl SemanticTree {
    /// An empty tree with this tag and these caps. Give every tree that is
    /// alive at once its own tag: ids are told apart by it.
    pub fn new(tag: u32, limits: Limits) -> SemanticTree {
        SemanticTree {
            tag,
            limits,
            slots: Vec::new(),
            free: Vec::new(),
            root: None,
            live: 0,
            text_bytes: 0,
        }
    }

    /// Live nodes.
    pub fn len(&self) -> usize {
        self.live as usize
    }

    /// Whether the tree has no nodes.
    pub fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// Bytes of text currently held, sensitive values excepted.
    pub fn text_bytes(&self) -> usize {
        self.text_bytes
    }

    /// Every live entry with its slot number.
    fn entries(&self) -> impl Iterator<Item = (u32, &Entry)> {
        (0..)
            .zip(&self.slots)
            .filter_map(|(slot, s)| s.entry.as_ref().map(|entry| (slot, entry)))
    }

    fn id_of(&self, slot: u32) -> NodeId {
        NodeId {
            tree: self.tag,
            slot,
            generation: self.slots[slot as usize].generation,
        }
    }

    /// The one place an id is trusted. Everything else goes through it.
    fn entry(&self, id: NodeId) -> Result<&Entry, TreeError> {
        if id.tree != self.tag {
            return Err(TreeError::ForeignTree);
        }
        let slot = self
            .slots
            .get(id.slot as usize)
            .ok_or(TreeError::UnknownNode)?;
        if id.generation > slot.generation {
            return Err(TreeError::UnknownNode);
        }
        match &slot.entry {
            Some(entry) if id.generation == slot.generation => Ok(entry),
            // A vacant slot's generation is one not yet issued, unless the
            // slot is retired at the maximum.
            None if id.generation == slot.generation && slot.generation != u32::MAX => {
                Err(TreeError::UnknownNode)
            }
            _ => Err(TreeError::Stale),
        }
    }

    fn entry_mut(&mut self, id: NodeId) -> Result<&mut Entry, TreeError> {
        self.entry(id)?;
        self.slots[id.slot as usize]
            .entry
            .as_mut()
            .ok_or(TreeError::UnknownNode)
    }

    /// The root, if any.
    pub fn root(&self) -> Option<NodeId> {
        self.root.map(|slot| self.id_of(slot))
    }

    /// The node behind `id`, for trusted readers.
    pub fn get(&self, id: NodeId) -> Result<&Node, TreeError> {
        self.entry(id).map(|entry| &entry.node)
    }

    /// The parent's current id.
    pub fn parent(&self, id: NodeId) -> Result<Option<NodeId>, TreeError> {
        Ok(self.entry(id)?.parent.map(|slot| self.id_of(slot)))
    }

    /// The children, in reading order.
    pub fn children(&self, id: NodeId) -> Result<Vec<NodeId>, TreeError> {
        let entry = self.entry(id)?;
        Ok(entry.children.iter().map(|&s| self.id_of(s)).collect())
    }

    /// The live targets of a relation.
    pub fn related(&self, id: NodeId, relation: Relation) -> Result<Vec<NodeId>, TreeError> {
        let entry = self.entry(id)?;
        let targets = match relation {
            Relation::DescribedBy => entry.described_by.as_slice(),
            Relation::Controls => entry.controls.as_slice(),
            Relation::OwnedBy => entry.owner.as_slice(),
        };
        Ok(targets
            .iter()
            .copied()
            .filter(|&target| self.entry(target).is_ok())
            .collect())
    }

    /// Every node, parents before children, siblings in order. This is the
    /// reading order.
    pub fn preorder(&self) -> Vec<NodeId> {
        let mut out = Vec::with_capacity(self.len());
        let mut pending: Vec<u32> = self.root.into_iter().collect();
        while let Some(slot) = pending.pop() {
            out.push(self.id_of(slot));
            if let Some(entry) = &self.slots[slot as usize].entry {
                pending.extend(entry.children.iter().rev().copied());
            }
        }
        out
    }

    /// The accessible name, following `labelled-by`. `Ok(None)` for an
    /// unnamed container or a decorative image; `Stale` if the label is gone.
    pub fn resolve_name(&self, id: NodeId) -> Result<Option<&Text>, TreeError> {
        let Some(name) = self.get(id)?.name() else {
            return Ok(None);
        };
        match name.label() {
            None => Ok(name.text()),
            Some(label) => self
                .get(label)?
                .name()
                .and_then(|n| n.text())
                .map(Some)
                .ok_or(TreeError::LabelTargetUnnamed),
        }
    }

    /// Every reference to a node that is gone. The host reports these; they
    /// are never passed over in silence.
    pub fn dangling(&self) -> Vec<(NodeId, Reference)> {
        let mut out = Vec::new();
        for id in self.preorder() {
            let Ok(entry) = self.entry(id) else { continue };
            let dead = |target: NodeId| self.entry(target).is_err();
            if entry.node.name().and_then(|n| n.label()).is_some_and(dead) {
                out.push((id, Reference::Name));
            }
            for (targets, relation) in [
                (entry.described_by.as_slice(), Relation::DescribedBy),
                (entry.controls.as_slice(), Relation::Controls),
                (entry.owner.as_slice(), Relation::OwnedBy),
            ] {
                if targets.iter().any(|&t| dead(t)) {
                    out.push((id, Reference::Relation(relation)));
                }
            }
        }
        out
    }

    /// Check a node's `labelled-by` before it enters the tree.
    fn check_name(&self, node: &Node, this: Option<NodeId>) -> Result<(), TreeError> {
        let Some(label) = node.name().and_then(|n| n.label()) else {
            return Ok(());
        };
        if this == Some(label) {
            return Err(TreeError::SelfReference);
        }
        match self.get(label)?.name().and_then(|n| n.text()) {
            Some(_) => Ok(()),
            None => Err(TreeError::LabelTargetUnnamed),
        }
    }

    /// A sensitive value has its own cap, outside the shared budget.
    fn check_secret(&self, sensitive: bool, value: Option<&Value>) -> Result<(), TreeError> {
        let limit = self.limits.max_secret_bytes;
        if sensitive && value.map_or(0, Value::text_bytes) > limit {
            return Err(TreeError::SecretTooLong { limit });
        }
        Ok(())
    }

    /// The text total after swapping `old` bytes for `new`, if within budget.
    fn budget(&self, old: usize, new: usize) -> Result<usize, TreeError> {
        (self.text_bytes - old)
            .checked_add(new)
            .filter(|&total| total <= self.limits.max_text_bytes)
            .ok_or(TreeError::TextBudget {
                limit: self.limits.max_text_bytes,
            })
    }

    /// Add `node` as the last child of `parent`, or as the root when `parent`
    /// is `None`.
    pub fn insert(
        &mut self,
        parent: Option<NodeId>,
        node: impl IntoNode,
    ) -> Result<NodeId, TreeError> {
        let node = node.into_node(Key);
        if node.is_unnamed_actionable() {
            return Err(TreeError::UnnamedActionable);
        }
        let (parent_slot, depth) = match parent {
            None if self.root.is_some() => return Err(TreeError::RootExists),
            None => (None, 1),
            Some(id) => (Some(id.slot), self.entry(id)?.depth.saturating_add(1)),
        };
        if depth > self.limits.max_depth {
            return Err(TreeError::TooDeep {
                limit: self.limits.max_depth,
            });
        }
        let too_many = TreeError::TooManyNodes {
            limit: self.limits.max_nodes,
        };
        if self.live >= self.limits.max_nodes {
            return Err(too_many);
        }
        self.check_name(&node, None)?;
        self.check_secret(node.is_sensitive(), node.value())?;
        let total = self.budget(0, node.text_bytes())?;

        let slot = match self.free.pop() {
            Some(slot) => slot,
            None => {
                let slot = u32::try_from(self.slots.len()).map_err(|_| too_many)?;
                self.slots.push(Slot {
                    generation: 0,
                    entry: None,
                });
                slot
            }
        };
        self.slots[slot as usize].entry = Some(Entry {
            node,
            parent: parent_slot,
            children: Vec::new(),
            depth,
            described_by: Vec::new(),
            controls: Vec::new(),
            owner: None,
        });
        match parent_slot {
            None => self.root = Some(slot),
            Some(p) => {
                if let Some(entry) = self.slots[p as usize].entry.as_mut() {
                    entry.children.push(slot);
                }
            }
        }
        self.live += 1;
        self.text_bytes = total;
        Ok(self.id_of(slot))
    }

    /// Put a different element where `id` was. Children and the relations
    /// this element declares stay; the returned id has a new generation and
    /// `id` is stale, including for whatever pointed at it (see
    /// [`SemanticTree::dangling`]). A sensitive element's replacement is
    /// sensitive too. To change only the name, use [`SemanticTree::rename`].
    pub fn replace(&mut self, id: NodeId, node: impl IntoNode) -> Result<NodeId, TreeError> {
        let mut node = node.into_node(Key);
        let old = self.get(id)?;
        if old.is_sensitive() {
            node.keep_secret();
        }
        if node.is_unnamed_actionable() {
            return Err(TreeError::UnnamedActionable);
        }
        let old_bytes = old.text_bytes();
        self.check_name(&node, Some(id))?;
        self.check_secret(node.is_sensitive(), node.value())?;
        let total = self.budget(old_bytes, node.text_bytes())?;

        let slot = &mut self.slots[id.slot as usize];
        let generation = slot
            .generation
            .checked_add(1)
            .ok_or(TreeError::GenerationsExhausted)?;
        let entry = slot.entry.as_mut().ok_or(TreeError::UnknownNode)?;
        entry.node = node;
        slot.generation = generation;
        self.text_bytes = total;
        Ok(NodeId { generation, ..id })
    }

    /// Give the same element another name. An element without one is refused
    /// with [`TreeError::NoName`].
    ///
    /// An id stands for what an element reads as, so every element that now
    /// reads differently gets a new generation:
    ///
    /// | Element | Because |
    /// |---|---|
    /// | `id` | its name changed |
    /// | each element `labelled-by` it | their name is its name |
    /// | each element `described-by` any of those | their description is that name |
    ///
    /// Every `labelled-by` and relation in the tree that pointed at one of
    /// them moves to the new id in the same step, and [`Renamed`] lists the
    /// old and new ids for the host. Nothing changes if any of them has no
    /// generation left. A label is one hop, so this never cascades further.
    pub fn rename(&mut self, id: NodeId, name: Name) -> Result<Renamed, TreeError> {
        let node = self.get(id)?;
        // Containers and decorative images have no name to change.
        if node.name().is_none() {
            return Err(TreeError::NoName);
        }
        let mut renamed = node.duplicate();
        renamed.set_name(name);
        self.check_name(&renamed, Some(id))?;
        let total = self.budget(node.text_bytes(), renamed.text_bytes())?;

        let labelled: BTreeSet<NodeId> = self
            .entries()
            .filter(|(_, entry)| entry.node.name().and_then(Name::label) == Some(id))
            .map(|(slot, _)| self.id_of(slot))
            .collect();
        // A label must keep a text name, or chains of labels could form.
        if renamed.name().and_then(Name::label).is_some() && !labelled.is_empty() {
            return Err(TreeError::LabelTargetUnnamed);
        }
        let mut changed = labelled;
        changed.insert(id);
        let described: Vec<NodeId> = self
            .entries()
            .filter(|(_, entry)| entry.described_by.iter().any(|t| changed.contains(t)))
            .map(|(slot, _)| self.id_of(slot))
            .collect();
        changed.extend(described);

        // Everything that can fail is checked before anything is written.
        let moved = changed
            .iter()
            .map(|&old| {
                let generation = old
                    .generation
                    .checked_add(1)
                    .ok_or(TreeError::GenerationsExhausted)?;
                Ok((old, NodeId { generation, ..old }))
            })
            .collect::<Result<BTreeMap<NodeId, NodeId>, TreeError>>()?;

        if let Some(entry) = self.slots[id.slot as usize].entry.as_mut() {
            entry.node = renamed;
        }
        let repoint = |target: &mut NodeId| {
            if let Some(&new) = moved.get(target) {
                *target = new;
            }
        };
        for entry in self.slots.iter_mut().filter_map(|s| s.entry.as_mut()) {
            if let Some(&new) = entry
                .node
                .name()
                .and_then(Name::label)
                .and_then(|label| moved.get(&label))
            {
                entry.node.set_name(Name::labelled_by(new));
            }
            entry.described_by.iter_mut().for_each(repoint);
            entry.controls.iter_mut().for_each(repoint);
            entry.owner.iter_mut().for_each(repoint);
        }
        for new in moved.values() {
            self.slots[new.slot as usize].generation = new.generation;
        }
        self.text_bytes = total;
        let new_id = NodeId {
            generation: id.generation + 1,
            ..id
        };
        Ok(Renamed {
            id: new_id,
            dependents: moved.into_iter().filter(|&(old, _)| old != id).collect(),
        })
    }

    /// Remove `id` and everything under it.
    pub fn remove(&mut self, id: NodeId) -> Result<(), TreeError> {
        match self.entry(id)?.parent {
            None => self.root = None,
            Some(parent) => {
                if let Some(entry) = self.slots[parent as usize].entry.as_mut() {
                    entry.children.retain(|&child| child != id.slot);
                }
            }
        }
        let mut pending = vec![id.slot];
        while let Some(index) = pending.pop() {
            let slot = &mut self.slots[index as usize];
            let Some(entry) = slot.entry.take() else {
                continue;
            };
            pending.extend(entry.children);
            self.live -= 1;
            self.text_bytes -= entry.node.text_bytes();
            // Retire rather than wrap: a slot at the maximum is never freed.
            if let Some(next) = slot.generation.checked_add(1) {
                slot.generation = next;
                if next != u32::MAX {
                    self.free.push(index);
                }
            }
        }
        Ok(())
    }

    /// Change the value of an element that stays the same element.
    pub fn set_value(&mut self, id: NodeId, value: Option<Value>) -> Result<(), TreeError> {
        let node = self.get(id)?;
        if value.is_some() && node.name().is_none() {
            return Err(TreeError::UnnamedActionable);
        }
        let sensitive = node.is_sensitive();
        self.check_secret(sensitive, value.as_ref())?;
        let shared = |v: Option<&Value>| v.filter(|_| !sensitive).map_or(0, Value::text_bytes);
        let total = self.budget(shared(node.value()), shared(value.as_ref()))?;
        self.entry_mut(id)?.node.set_value(value);
        self.text_bytes = total;
        Ok(())
    }

    /// Change the states of an element.
    pub fn set_states(&mut self, id: NodeId, states: States) -> Result<(), TreeError> {
        self.entry_mut(id)?.node.set_states(states);
        Ok(())
    }

    /// Relate `from` to `to`. Both must be live and different.
    pub fn relate(
        &mut self,
        from: NodeId,
        relation: Relation,
        to: NodeId,
    ) -> Result<(), TreeError> {
        self.entry(to)?;
        self.entry(from)?;
        if from == to {
            return Err(TreeError::SelfReference);
        }
        // Forget dead targets first, so churn cannot fill the list.
        let mut live = self.related(from, relation)?;
        if live.contains(&to) {
            return Ok(());
        }
        let limit = self.limits.max_relations;
        if relation != Relation::OwnedBy && live.len() >= limit {
            return Err(TreeError::TooManyRelations { limit });
        }
        live.push(to);
        let entry = self.entry_mut(from)?;
        match relation {
            Relation::DescribedBy => entry.described_by = live,
            Relation::Controls => entry.controls = live,
            Relation::OwnedBy => entry.owner = Some(to),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::sealed::Sealed;
    use crate::{authored_name, ActionKind, ContainerRole, RiskClass};

    fn button() -> Node {
        Node::button(authored_name!("Save"))
    }

    /// Put slot 0 at a chosen generation, as if it had been reused that often.
    fn tree_at(generation: u32) -> (SemanticTree, NodeId) {
        let mut tree = SemanticTree::new(1, Limits::default());
        let first = tree.insert(None, button()).unwrap();
        tree.slots[0].generation = generation;
        (tree, NodeId::from_parts(1, first.slot, generation))
    }

    /// CWE-190: removing at the last generation retires the slot. Were the
    /// counter to wrap, id (0, 0) would come back to life.
    #[test]
    fn a_generation_never_wraps() {
        for start in [u32::MAX - 1, u32::MAX] {
            let (mut tree, id) = tree_at(start);
            tree.remove(id).unwrap();
            let next = tree.insert(None, button()).unwrap();
            assert_eq!(next.parts(), (1, 1, 0), "the retired slot is not reused");
            assert_eq!(
                tree.get(NodeId::from_parts(1, 0, 0)).err(),
                Some(TreeError::Stale)
            );
            assert_eq!(tree.get(id).err(), Some(TreeError::Stale));
        }
    }

    #[test]
    fn replace_or_rename_at_the_last_generation_is_refused_and_changes_nothing() {
        let (mut tree, id) = tree_at(u32::MAX);
        let before = tree.text_bytes();
        let longer = Node::button(authored_name!("Save as"));
        assert_eq!(
            tree.replace(id, longer),
            Err(TreeError::GenerationsExhausted)
        );
        assert_eq!(
            tree.rename(id, authored_name!("Save as")),
            Err(TreeError::GenerationsExhausted)
        );
        assert_eq!(tree.text_bytes(), before);
        assert!(tree.get(id).is_ok());
    }

    #[test]
    fn the_last_issued_generation_is_still_usable() {
        let (mut tree, id) = tree_at(u32::MAX - 1);
        let last = tree.replace(id, button()).unwrap();
        assert_eq!(last.parts(), (1, 0, u32::MAX));
        assert!(tree.get(last).is_ok());
        assert_eq!(tree.get(id).err(), Some(TreeError::Stale));
    }

    /// One dependent with no generation left refuses the whole rename.
    #[test]
    fn a_rename_with_an_exhausted_dependent_changes_nothing() {
        let mut tree = SemanticTree::new(1, Limits::default());
        let label = tree.insert(None, button()).unwrap();
        let dependent = tree
            .insert(Some(label), Node::button(Name::labelled_by(label)))
            .unwrap();
        tree.slots[1].generation = u32::MAX;
        let dependent = NodeId::from_parts(1, dependent.slot, u32::MAX);
        let bytes = tree.text_bytes();
        assert_eq!(
            tree.rename(label, authored_name!("Delete")),
            Err(TreeError::GenerationsExhausted)
        );
        assert_eq!(tree.text_bytes(), bytes);
        for id in [label, dependent] {
            assert_eq!(tree.resolve_name(id).unwrap().unwrap().as_str(), "Save");
        }
    }

    /// H1, the second line of defence. The types already keep a nameless
    /// actionable node from being built outside this crate; the tree refuses
    /// one all the same.
    #[test]
    fn a_nameless_actionable_node_is_refused() {
        let mut tree = SemanticTree::new(1, Limits::default());
        let root = tree
            .insert(None, Node::container(ContainerRole::Group))
            .unwrap();
        let nameless = || Node::container(ContainerRole::Group).into_node(Key);
        for make in [
            |n: Node| n.with_declared_action(ActionKind::Invoke, RiskClass::Safe),
            |n: Node| n.with_action(ActionKind::Focus),
            |n: Node| n.with_value(Value::Text(crate::authored_text!("v"))),
            |n: Node| n.sensitive(),
        ] {
            let refused = Err(TreeError::UnnamedActionable);
            assert_eq!(tree.insert(Some(root), make(nameless())), refused);
            assert_eq!(tree.replace(root, make(nameless())), refused);
        }
    }

    #[test]
    fn every_error_has_a_message() {
        for error in [
            TreeError::Stale,
            TreeError::UnknownNode,
            TreeError::ForeignTree,
            TreeError::RootExists,
            TreeError::TooManyNodes { limit: 1 },
            TreeError::TooDeep { limit: 1 },
            TreeError::TextBudget { limit: 1 },
            TreeError::TooManyRelations { limit: 1 },
            TreeError::SelfReference,
            TreeError::LabelTargetUnnamed,
            TreeError::GenerationsExhausted,
            TreeError::UnnamedActionable,
            TreeError::NoName,
            TreeError::SecretTooLong { limit: 1 },
        ] {
            assert!(!error.to_string().is_empty());
        }
    }
}
