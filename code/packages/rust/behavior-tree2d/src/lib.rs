//! # BehaviorTree2D (ITEM-50)
//!
//! Deterministic, pure-integer 2D behavior tree engine with:
//! - Fixed-capacity [`BehaviorTree`] (`MAX_NODES = 64`, `MAX_DEPTH = 16`,
//!   `MAX_VISIT_BUDGET = 128`, `MAX_BLACKBOARD_KEYS = 32`)
//! - Pure-integer [`Blackboard`] (`i32` slots `0..MAX_BLACKBOARD_KEYS`)
//! - Strict `CWE-835` cycle, self-loop, shared-node, unreachable-node, depth,
//!   and visit-budget guards enforced at [`BehaviorTree::validate`] and [`decode_tree`]
//! - Overflow-safe [`Cooldown`](NodeKind::Cooldown) arithmetic using `saturating_add`
//! - Zero heap allocations on all hot paths
//! - Canonical little-endian binary codec `GBT1` ([`encode_tree`], [`decode_tree`],
//!   [`from_snapshot`], [`tree_digest`]) with trailing SHA-256 checksum and atomic
//!   destination preservation on decode error
//!
//! ```text
//! +-------------------------------------------------------------------+
//! | GBT1 Binary Snapshot Layout (52..=872 bytes)                      |
//! +--------+---------+------------+------+----------------+-----------+
//! | Magic  | Version | NodeCount  | Root | ChildPoolLen   | ChildPool |
//! | "GBT1" |   u8=1  |  1..=64    | u8   |    0..=64      | [u8; len] |
//! +--------+---------+------------+------+----------------+-----------+
//! | Node Records (node_count * 12 bytes, LE)      | SHA-256 (32 B)    |
//! +-----------------------------------------------+-------------------+
//! ```

#![forbid(unsafe_code)]
#![deny(missing_docs)]

/// Generated zero-capability witness module.
pub mod capabilities;

use coding_adventures_sha256::sha256;

/// Maximum number of nodes in a [`BehaviorTree`].
pub const MAX_NODES: usize = 64;

/// Maximum tree depth (root is depth 1).
pub const MAX_DEPTH: usize = 16;

/// Maximum node visits permitted during a single [`tick`] call (`CWE-835` guard).
pub const MAX_VISIT_BUDGET: usize = 128;

/// Number of `i32` slots in a [`Blackboard`].
pub const MAX_BLACKBOARD_KEYS: usize = 32;

/// Maximum number of child edge entries stored in [`BehaviorTree`].
pub const MAX_CHILD_POOL: usize = 64;

/// Canonical binary snapshot magic header (`"GBT1"`).
pub const SNAPSHOT_MAGIC: [u8; 4] = *b"GBT1";

/// Canonical binary snapshot format version.
pub const SNAPSHOT_VERSION: u8 = 1;

/// Fixed header size in bytes (`magic[4] + version + node_count + root + child_pool_len`).
pub const HEADER_BYTES: usize = 8;

/// Fixed encoded size of one [`BtNode`] record in bytes.
pub const NODE_RECORD_BYTES: usize = 12;

/// Trailing SHA-256 checksum size in bytes.
pub const CHECKSUM_BYTES: usize = 32;

/// Minimum valid `GBT1` snapshot size in bytes (1 node, 0 child edges).
pub const MIN_SNAPSHOT_BYTES: usize = HEADER_BYTES + NODE_RECORD_BYTES + CHECKSUM_BYTES;

/// Maximum valid `GBT1` snapshot size in bytes (64 nodes, 64 child edges).
pub const MAX_SNAPSHOT_BYTES: usize =
    HEADER_BYTES + MAX_CHILD_POOL + (MAX_NODES * NODE_RECORD_BYTES) + CHECKSUM_BYTES;

/// Execution status returned by behavior tree nodes and [`tick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeStatus {
    /// Node completed successfully.
    Success,
    /// Node failed.
    Failure,
    /// Node is still running and will resume on the next tick.
    Running,
}

/// Integer comparison operator used by [`NodeKind::Condition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum CompareOp {
    /// `lhs == rhs`
    Eq = 0,
    /// `lhs != rhs`
    Ne = 1,
    /// `lhs < rhs`
    Lt = 2,
    /// `lhs <= rhs`
    Le = 3,
    /// `lhs > rhs`
    Gt = 4,
    /// `lhs >= rhs`
    Ge = 5,
}

impl CompareOp {
    /// Decodes a `u8` tag into a [`CompareOp`].
    pub const fn from_u8(raw: u8) -> Result<Self, BtError> {
        match raw {
            0 => Ok(Self::Eq),
            1 => Ok(Self::Ne),
            2 => Ok(Self::Lt),
            3 => Ok(Self::Le),
            4 => Ok(Self::Gt),
            5 => Ok(Self::Ge),
            _ => Err(BtError::InvalidCompareOp),
        }
    }

    /// Returns the canonical `u8` tag for this operator.
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Evaluates `lhs <op> rhs` in pure integer arithmetic.
    pub const fn eval(self, lhs: i32, rhs: i32) -> bool {
        match self {
            Self::Eq => lhs == rhs,
            Self::Ne => lhs != rhs,
            Self::Lt => lhs < rhs,
            Self::Le => lhs <= rhs,
            Self::Gt => lhs > rhs,
            Self::Ge => lhs >= rhs,
        }
    }
}

/// Structural kind and static parameters of a [`BtNode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// Evaluates children in order; fails immediately on `Failure`, succeeds when all succeed.
    Sequence {
        /// Starting index into [`BehaviorTree`]'s child pool.
        first_child: u8,
        /// Number of children (`1..=MAX_NODES`).
        child_count: u8,
    },
    /// Evaluates children in order; succeeds immediately on `Success`, fails when all fail.
    Selector {
        /// Starting index into [`BehaviorTree`]'s child pool.
        first_child: u8,
        /// Number of children (`1..=MAX_NODES`).
        child_count: u8,
    },
    /// Inverts child `Success` <-> `Failure` and preserves `Running`.
    Inverter {
        /// Child node index.
        child: u8,
    },
    /// Repeats child up to `count` successes; resets and fails if child fails.
    Repeat {
        /// Child node index.
        child: u8,
        /// Target repetition count (`>= 1`).
        count: u16,
    },
    /// Gates child execution behind a `duration`-tick cooldown after completion.
    Cooldown {
        /// Child node index.
        child: u8,
        /// Cooldown duration in simulation ticks.
        duration: u32,
    },
    /// Compares `blackboard[key]` against `rhs` using `op`.
    Condition {
        /// Blackboard key index (`0..MAX_BLACKBOARD_KEYS`).
        key: u8,
        /// Comparison operator.
        op: CompareOp,
        /// Right-hand side integer constant.
        rhs: i32,
    },
    /// Invokes [`ActionHandler::execute`] with `action_id`.
    Action {
        /// Application-defined action identifier.
        action_id: u32,
    },
}

/// A single node in a [`BehaviorTree`], pairing its static [`NodeKind`] with bounded runtime state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BtNode {
    /// Static node kind and parameters.
    pub kind: NodeKind,
    /// Active child offset for [`NodeKind::Sequence`] / [`NodeKind::Selector`] when `Running`.
    pub running_child: u8,
    /// Completed success count for [`NodeKind::Repeat`] when `Running`.
    pub repeat_progress: u16,
    /// Whether [`NodeKind::Cooldown`] currently has an active cooldown deadline.
    pub cooldown_active: bool,
    /// Simulation tick at which [`NodeKind::Cooldown`] becomes ready again.
    pub cooldown_until: u32,
}

impl BtNode {
    const fn default_with_kind(kind: NodeKind) -> Self {
        Self {
            kind,
            running_child: 0,
            repeat_progress: 0,
            cooldown_active: false,
            cooldown_until: 0,
        }
    }

    const fn empty() -> Self {
        Self::default_with_kind(NodeKind::Action { action_id: 0 })
    }

    fn reset_runtime(&mut self) {
        self.running_child = 0;
        self.repeat_progress = 0;
        self.cooldown_active = false;
        self.cooldown_until = 0;
    }
}

/// Errors returned by [`BehaviorTree`], [`Blackboard`], [`tick`], and the `GBT1` codec.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtError {
    /// Tree contains zero nodes.
    EmptyTree,
    /// Tree exceeds `MAX_NODES` (64).
    NodeLimitExceeded,
    /// Child edge pool exceeds `MAX_CHILD_POOL` (64).
    ChildPoolExceeded,
    /// Node or root index is out of bounds.
    InvalidNodeIndex,
    /// Composite node has zero or out-of-range children.
    InvalidChildCount,
    /// Repeat node has count `0`.
    InvalidRepeatCount,
    /// Blackboard key is `>= MAX_BLACKBOARD_KEYS` (32).
    InvalidBlackboardKey,
    /// Unknown comparison operator tag.
    InvalidCompareOp,
    /// Unknown binary node kind tag.
    InvalidNodeKind,
    /// Cycle or self-loop detected during tree validation (`CWE-835`).
    CycleDetected,
    /// Node has more than one parent (DAG rather than tree).
    SharedNodeDetected,
    /// One or more nodes are not reachable from `root`.
    UnreachableNode,
    /// Tree depth exceeds `MAX_DEPTH` (16).
    MaxDepthExceeded,
    /// Single `tick()` exceeded `MAX_VISIT_BUDGET` (128) node visits (`CWE-835`).
    VisitBudgetExceeded,
    /// Tree was mutated and not yet validated.
    TreeNotValidated,
    /// Output buffer is smaller than required snapshot length.
    BufferTooSmall,
    /// Snapshot header does not start with `GBT1`.
    InvalidSnapshotMagic,
    /// Snapshot version is not `1`.
    InvalidSnapshotVersion,
    /// Snapshot length is outside `52..=872` or does not match header counts.
    InvalidSnapshotLength,
    /// Trailing SHA-256 checksum does not match payload.
    ChecksumMismatch,
    /// Snapshot payload contains non-canonical or invalid field values.
    CorruptSnapshotData,
}

/// Validates node count against `1..=MAX_NODES`.
pub const fn validate_node_count(n: usize) -> Result<bool, BtError> {
    if n == 0 {
        Err(BtError::EmptyTree)
    } else if n > MAX_NODES {
        Err(BtError::NodeLimitExceeded)
    } else {
        Ok(true)
    }
}

/// Validates tree depth against `1..=MAX_DEPTH`.
pub const fn validate_depth(d: usize) -> Result<bool, BtError> {
    if d >= 1 && d <= MAX_DEPTH {
        Ok(true)
    } else {
        Err(BtError::MaxDepthExceeded)
    }
}

/// Validates visit count against `0..=MAX_VISIT_BUDGET`.
pub const fn validate_visit_budget(v: usize) -> Result<bool, BtError> {
    if v <= MAX_VISIT_BUDGET {
        Ok(true)
    } else {
        Err(BtError::VisitBudgetExceeded)
    }
}

/// Validates a blackboard key index against `0..MAX_BLACKBOARD_KEYS`.
pub const fn validate_blackboard_key(k: u8) -> Result<bool, BtError> {
    if (k as usize) < MAX_BLACKBOARD_KEYS {
        Ok(true)
    } else {
        Err(BtError::InvalidBlackboardKey)
    }
}

/// Validates a `GBT1` snapshot byte length against `MIN_SNAPSHOT_BYTES..=MAX_SNAPSHOT_BYTES`.
pub const fn validate_snapshot_len(n: usize) -> Result<bool, BtError> {
    if n >= MIN_SNAPSHOT_BYTES && n <= MAX_SNAPSHOT_BYTES {
        Ok(true)
    } else {
        Err(BtError::InvalidSnapshotLength)
    }
}

/// Fixed-capacity pure-integer blackboard (`i32` slots `0..MAX_BLACKBOARD_KEYS`).
///
/// Unset slots are guaranteed to hold `0` and have their bit cleared in `occupied`,
/// ensuring [`PartialEq`] and [`Eq`] compare live state canonically.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Blackboard {
    slots: [i32; MAX_BLACKBOARD_KEYS],
    occupied: u32,
}

impl Default for Blackboard {
    fn default() -> Self {
        Self::new()
    }
}

impl Blackboard {
    /// Creates an empty [`Blackboard`] with all 32 slots cleared to `0`.
    pub const fn new() -> Self {
        Self {
            slots: [0; MAX_BLACKBOARD_KEYS],
            occupied: 0,
        }
    }

    /// Returns the integer value at `key` (`0` if unset), or [`BtError::InvalidBlackboardKey`].
    pub const fn get(&self, key: u8) -> Result<i32, BtError> {
        if (key as usize) >= MAX_BLACKBOARD_KEYS {
            return Err(BtError::InvalidBlackboardKey);
        }
        Ok(self.slots[key as usize])
    }

    /// Returns `Some(value)` if `key` is set, `None` if unset, or [`BtError::InvalidBlackboardKey`].
    pub const fn get_opt(&self, key: u8) -> Result<Option<i32>, BtError> {
        if (key as usize) >= MAX_BLACKBOARD_KEYS {
            return Err(BtError::InvalidBlackboardKey);
        }
        if (self.occupied & (1u32 << key)) != 0 {
            Ok(Some(self.slots[key as usize]))
        } else {
            Ok(None)
        }
    }

    /// Sets `key` to `value`, marking it occupied.
    pub fn set(&mut self, key: u8, value: i32) -> Result<(), BtError> {
        validate_blackboard_key(key)?;
        self.slots[key as usize] = value;
        self.occupied |= 1u32 << key;
        Ok(())
    }

    /// Clears `key` back to `0` and marks it unset.
    pub fn clear(&mut self, key: u8) -> Result<(), BtError> {
        validate_blackboard_key(key)?;
        self.slots[key as usize] = 0;
        self.occupied &= !(1u32 << key);
        Ok(())
    }

    /// Returns `true` if `key` has been set.
    pub const fn is_set(&self, key: u8) -> Result<bool, BtError> {
        if (key as usize) >= MAX_BLACKBOARD_KEYS {
            return Err(BtError::InvalidBlackboardKey);
        }
        Ok((self.occupied & (1u32 << key)) != 0)
    }

    /// Clears all slots in the blackboard.
    pub fn reset(&mut self) {
        self.slots = [0; MAX_BLACKBOARD_KEYS];
        self.occupied = 0;
    }
}

/// Callback interface for [`NodeKind::Action`] leaf execution.
pub trait ActionHandler {
    /// Executes `action_id` at `sim_tick` with mutable access to `blackboard`.
    fn execute(&mut self, action_id: u32, blackboard: &mut Blackboard, sim_tick: u32)
        -> NodeStatus;
}

impl<F> ActionHandler for F
where
    F: FnMut(u32, &mut Blackboard, u32) -> NodeStatus,
{
    fn execute(
        &mut self,
        action_id: u32,
        blackboard: &mut Blackboard,
        sim_tick: u32,
    ) -> NodeStatus {
        self(action_id, blackboard, sim_tick)
    }
}

/// Fixed-capacity deterministic behavior tree.
#[derive(Debug, Clone, Copy)]
pub struct BehaviorTree {
    nodes: [BtNode; MAX_NODES],
    node_count: u8,
    root: u8,
    child_pool: [u8; MAX_CHILD_POOL],
    child_pool_len: u8,
    validated: bool,
}

impl Default for BehaviorTree {
    fn default() -> Self {
        Self::new()
    }
}

impl PartialEq for BehaviorTree {
    fn eq(&self, other: &Self) -> bool {
        if self.node_count != other.node_count
            || self.root != other.root
            || self.child_pool_len != other.child_pool_len
            || self.validated != other.validated
        {
            return false;
        }
        let nc = self.node_count as usize;
        let cp = self.child_pool_len as usize;
        self.nodes[..nc] == other.nodes[..nc] && self.child_pool[..cp] == other.child_pool[..cp]
    }
}

impl Eq for BehaviorTree {}

impl BehaviorTree {
    /// Creates an empty [`BehaviorTree`].
    pub const fn new() -> Self {
        Self {
            nodes: [BtNode::empty(); MAX_NODES],
            node_count: 0,
            root: 0,
            child_pool: [0; MAX_CHILD_POOL],
            child_pool_len: 0,
            validated: false,
        }
    }

    /// Returns the number of nodes currently in the tree.
    pub const fn node_count(&self) -> usize {
        self.node_count as usize
    }

    /// Returns the root node index.
    pub const fn root(&self) -> u8 {
        self.root
    }

    /// Returns `true` if [`BehaviorTree::validate`] has succeeded since the last mutation.
    pub const fn is_validated(&self) -> bool {
        self.validated
    }

    /// Returns a reference to node `idx`.
    pub fn node(&self, idx: u8) -> Result<&BtNode, BtError> {
        let i = idx as usize;
        if i >= self.node_count as usize {
            return Err(BtError::InvalidNodeIndex);
        }
        Ok(&self.nodes[i])
    }

    /// Returns the child index slice for a composite node.
    pub fn child_slice(&self, first_child: u8, child_count: u8) -> Result<&[u8], BtError> {
        let start = first_child as usize;
        let count = child_count as usize;
        let end = start.checked_add(count).ok_or(BtError::InvalidChildCount)?;
        if end > self.child_pool_len as usize {
            return Err(BtError::InvalidChildCount);
        }
        Ok(&self.child_pool[start..end])
    }

    /// Sets the root node index (invalidating cached validation).
    pub fn set_root(&mut self, root: u8) -> Result<(), BtError> {
        if (root as usize) >= self.node_count as usize {
            return Err(BtError::InvalidNodeIndex);
        }
        self.root = root;
        self.validated = false;
        Ok(())
    }

    /// Resets runtime execution state (`running_child`, `repeat_progress`, `cooldown_*`) on all nodes.
    pub fn reset_runtime(&mut self) {
        let nc = self.node_count as usize;
        let mut i = 0;
        while i < nc {
            self.nodes[i].reset_runtime();
            i += 1;
        }
    }

    fn push_node(&mut self, kind: NodeKind) -> Result<u8, BtError> {
        let idx = self.node_count as usize;
        if idx >= MAX_NODES {
            return Err(BtError::NodeLimitExceeded);
        }
        self.nodes[idx] = BtNode::default_with_kind(kind);
        self.node_count = (idx + 1) as u8;
        self.validated = false;
        Ok(idx as u8)
    }

    fn push_children(&mut self, children: &[u8]) -> Result<(u8, u8), BtError> {
        if children.is_empty() || children.len() > MAX_NODES {
            return Err(BtError::InvalidChildCount);
        }
        let start = self.child_pool_len as usize;
        let end = start
            .checked_add(children.len())
            .ok_or(BtError::ChildPoolExceeded)?;
        if end > MAX_CHILD_POOL {
            return Err(BtError::ChildPoolExceeded);
        }
        let mut i = 0;
        while i < children.len() {
            self.child_pool[start + i] = children[i];
            i += 1;
        }
        self.child_pool_len = end as u8;
        Ok((start as u8, children.len() as u8))
    }

    /// Appends a [`NodeKind::Sequence`] node and returns its index.
    pub fn add_sequence(&mut self, children: &[u8]) -> Result<u8, BtError> {
        if self.node_count as usize >= MAX_NODES {
            return Err(BtError::NodeLimitExceeded);
        }
        let (first_child, child_count) = self.push_children(children)?;
        self.push_node(NodeKind::Sequence {
            first_child,
            child_count,
        })
    }

    /// Appends a [`NodeKind::Selector`] node and returns its index.
    pub fn add_selector(&mut self, children: &[u8]) -> Result<u8, BtError> {
        if self.node_count as usize >= MAX_NODES {
            return Err(BtError::NodeLimitExceeded);
        }
        let (first_child, child_count) = self.push_children(children)?;
        self.push_node(NodeKind::Selector {
            first_child,
            child_count,
        })
    }

    /// Appends a [`NodeKind::Inverter`] node and returns its index.
    pub fn add_inverter(&mut self, child: u8) -> Result<u8, BtError> {
        self.push_node(NodeKind::Inverter { child })
    }

    /// Appends a [`NodeKind::Repeat`] node (`count >= 1`) and returns its index.
    pub fn add_repeat(&mut self, child: u8, count: u16) -> Result<u8, BtError> {
        if count == 0 {
            return Err(BtError::InvalidRepeatCount);
        }
        self.push_node(NodeKind::Repeat { child, count })
    }

    /// Appends a [`NodeKind::Cooldown`] node and returns its index.
    pub fn add_cooldown(&mut self, child: u8, duration: u32) -> Result<u8, BtError> {
        self.push_node(NodeKind::Cooldown { child, duration })
    }

    /// Appends a [`NodeKind::Condition`] node and returns its index.
    pub fn add_condition(&mut self, key: u8, op: CompareOp, rhs: i32) -> Result<u8, BtError> {
        validate_blackboard_key(key)?;
        self.push_node(NodeKind::Condition { key, op, rhs })
    }

    /// Appends a [`NodeKind::Action`] node and returns its index.
    pub fn add_action(&mut self, action_id: u32) -> Result<u8, BtError> {
        self.push_node(NodeKind::Action { action_id })
    }

    /// Validates tree topology iteratively (`CWE-835` guard):
    /// - non-empty and within `MAX_NODES`
    /// - valid `root` and all child indices in bounds
    /// - no self-loops, cycles, or shared nodes (DAGs)
    /// - no unreachable nodes
    /// - depth `<= MAX_DEPTH` (16)
    pub fn validate(&mut self) -> Result<(), BtError> {
        self.validated = false;
        let nc = self.node_count as usize;
        validate_node_count(nc)?;
        if (self.root as usize) >= nc {
            return Err(BtError::InvalidNodeIndex);
        }
        if (self.child_pool_len as usize) > MAX_CHILD_POOL {
            return Err(BtError::ChildPoolExceeded);
        }

        // Phase 1: Validate per-node static parameters.
        let mut idx = 0usize;
        while idx < nc {
            match self.nodes[idx].kind {
                NodeKind::Sequence {
                    first_child,
                    child_count,
                }
                | NodeKind::Selector {
                    first_child,
                    child_count,
                } => {
                    if child_count == 0 {
                        return Err(BtError::InvalidChildCount);
                    }
                    let start = first_child as usize;
                    let end = start
                        .checked_add(child_count as usize)
                        .ok_or(BtError::InvalidChildCount)?;
                    if end > self.child_pool_len as usize {
                        return Err(BtError::InvalidChildCount);
                    }
                    let mut c = start;
                    while c < end {
                        let child = self.child_pool[c] as usize;
                        if child >= nc {
                            return Err(BtError::InvalidNodeIndex);
                        }
                        if child == idx {
                            return Err(BtError::CycleDetected);
                        }
                        c += 1;
                    }
                }
                NodeKind::Inverter { child } | NodeKind::Cooldown { child, .. } => {
                    if (child as usize) >= nc {
                        return Err(BtError::InvalidNodeIndex);
                    }
                    if child as usize == idx {
                        return Err(BtError::CycleDetected);
                    }
                }
                NodeKind::Repeat { child, count } => {
                    if count == 0 {
                        return Err(BtError::InvalidRepeatCount);
                    }
                    if (child as usize) >= nc {
                        return Err(BtError::InvalidNodeIndex);
                    }
                    if child as usize == idx {
                        return Err(BtError::CycleDetected);
                    }
                }
                NodeKind::Condition { key, .. } => {
                    validate_blackboard_key(key)?;
                }
                NodeKind::Action { .. } => {}
            }
            idx += 1;
        }

        // Phase 2: Iterative DFS from `root` checking cycles, shared nodes, depth, and reachability.
        // `visit_state`: 0 = unvisited, 1 = on active stack, 2 = completed.
        let mut visit_state = [0u8; MAX_NODES];
        // Stack entries: (node_idx, next_child_offset, depth)
        let mut stack = [(0u8, 0u8, 0u8); MAX_NODES];
        let mut sp = 0usize;

        visit_state[self.root as usize] = 1;
        stack[sp] = (self.root, 0, 1);
        sp += 1;

        while sp > 0 {
            let (node_idx, child_pos, depth) = stack[sp - 1];
            validate_depth(depth as usize)?;

            let next_child: Option<u8> = match self.nodes[node_idx as usize].kind {
                NodeKind::Sequence {
                    first_child,
                    child_count,
                }
                | NodeKind::Selector {
                    first_child,
                    child_count,
                } => {
                    if child_pos < child_count {
                        Some(self.child_pool[first_child as usize + child_pos as usize])
                    } else {
                        None
                    }
                }
                NodeKind::Inverter { child }
                | NodeKind::Repeat { child, .. }
                | NodeKind::Cooldown { child, .. } => {
                    if child_pos == 0 {
                        Some(child)
                    } else {
                        None
                    }
                }
                NodeKind::Condition { .. } | NodeKind::Action { .. } => None,
            };

            if let Some(c_idx) = next_child {
                stack[sp - 1].1 = child_pos + 1;
                match visit_state[c_idx as usize] {
                    1 => return Err(BtError::CycleDetected),
                    2 => return Err(BtError::SharedNodeDetected),
                    _ => {
                        let next_depth = depth.checked_add(1).ok_or(BtError::MaxDepthExceeded)?;
                        validate_depth(next_depth as usize)?;
                        visit_state[c_idx as usize] = 1;
                        if sp >= MAX_NODES {
                            return Err(BtError::NodeLimitExceeded);
                        }
                        stack[sp] = (c_idx, 0, next_depth);
                        sp += 1;
                    }
                }
            } else {
                visit_state[node_idx as usize] = 2;
                sp -= 1;
            }
        }

        // Phase 3: Ensure every node in `0..nc` was reached.
        let mut i = 0usize;
        while i < nc {
            if visit_state[i] != 2 {
                return Err(BtError::UnreachableNode);
            }
            i += 1;
        }

        self.validated = true;
        Ok(())
    }

    /// Executes one deterministic tick of the behavior tree using an explicit bounded stack.
    pub fn tick(
        &mut self,
        blackboard: &mut Blackboard,
        handler: &mut impl ActionHandler,
        sim_tick: u32,
    ) -> Result<NodeStatus, BtError> {
        if !self.validated {
            self.validate()?;
        }

        #[derive(Clone, Copy)]
        enum Phase {
            Enter,
            Resume,
        }

        #[derive(Clone, Copy)]
        struct Frame {
            node_idx: u8,
            phase: Phase,
            child_pos: u8,
        }

        let mut stack = [Frame {
            node_idx: 0,
            phase: Phase::Enter,
            child_pos: 0,
        }; MAX_DEPTH];
        let mut sp = 0usize;
        let mut visits = 0usize;
        let mut last_result = NodeStatus::Failure;

        stack[sp] = Frame {
            node_idx: self.root,
            phase: Phase::Enter,
            child_pos: 0,
        };
        sp += 1;

        while sp > 0 {
            let frame = stack[sp - 1];
            let node_idx = frame.node_idx as usize;

            match frame.phase {
                Phase::Enter => {
                    visits += 1;
                    validate_visit_budget(visits)?;

                    match self.nodes[node_idx].kind {
                        NodeKind::Condition { key, op, rhs } => {
                            let lhs = blackboard.get(key)?;
                            last_result = if op.eval(lhs, rhs) {
                                NodeStatus::Success
                            } else {
                                NodeStatus::Failure
                            };
                            sp -= 1;
                        }
                        NodeKind::Action { action_id } => {
                            last_result = handler.execute(action_id, blackboard, sim_tick);
                            sp -= 1;
                        }
                        NodeKind::Sequence {
                            first_child,
                            child_count,
                        }
                        | NodeKind::Selector {
                            first_child,
                            child_count,
                        } => {
                            let resume_pos = self.nodes[node_idx].running_child;
                            let pos = if resume_pos < child_count {
                                resume_pos
                            } else {
                                0
                            };
                            stack[sp - 1].phase = Phase::Resume;
                            stack[sp - 1].child_pos = pos;
                            if sp >= MAX_DEPTH {
                                return Err(BtError::MaxDepthExceeded);
                            }
                            let child = self.child_pool[first_child as usize + pos as usize];
                            stack[sp] = Frame {
                                node_idx: child,
                                phase: Phase::Enter,
                                child_pos: 0,
                            };
                            sp += 1;
                        }
                        NodeKind::Inverter { child } => {
                            stack[sp - 1].phase = Phase::Resume;
                            if sp >= MAX_DEPTH {
                                return Err(BtError::MaxDepthExceeded);
                            }
                            stack[sp] = Frame {
                                node_idx: child,
                                phase: Phase::Enter,
                                child_pos: 0,
                            };
                            sp += 1;
                        }
                        NodeKind::Repeat { child, count } => {
                            if self.nodes[node_idx].repeat_progress >= count {
                                self.nodes[node_idx].repeat_progress = 0;
                                last_result = NodeStatus::Success;
                                sp -= 1;
                            } else {
                                stack[sp - 1].phase = Phase::Resume;
                                if sp >= MAX_DEPTH {
                                    return Err(BtError::MaxDepthExceeded);
                                }
                                stack[sp] = Frame {
                                    node_idx: child,
                                    phase: Phase::Enter,
                                    child_pos: 0,
                                };
                                sp += 1;
                            }
                        }
                        NodeKind::Cooldown { child, .. } => {
                            let node = &self.nodes[node_idx];
                            if node.cooldown_active && sim_tick < node.cooldown_until {
                                last_result = NodeStatus::Failure;
                                sp -= 1;
                            } else {
                                stack[sp - 1].phase = Phase::Resume;
                                if sp >= MAX_DEPTH {
                                    return Err(BtError::MaxDepthExceeded);
                                }
                                stack[sp] = Frame {
                                    node_idx: child,
                                    phase: Phase::Enter,
                                    child_pos: 0,
                                };
                                sp += 1;
                            }
                        }
                    }
                }
                Phase::Resume => match self.nodes[node_idx].kind {
                    NodeKind::Sequence {
                        first_child,
                        child_count,
                    } => match last_result {
                        NodeStatus::Success => {
                            let next_pos = frame.child_pos + 1;
                            if next_pos < child_count {
                                stack[sp - 1].child_pos = next_pos;
                                if sp >= MAX_DEPTH {
                                    return Err(BtError::MaxDepthExceeded);
                                }
                                let child =
                                    self.child_pool[first_child as usize + next_pos as usize];
                                stack[sp] = Frame {
                                    node_idx: child,
                                    phase: Phase::Enter,
                                    child_pos: 0,
                                };
                                sp += 1;
                            } else {
                                self.nodes[node_idx].running_child = 0;
                                last_result = NodeStatus::Success;
                                sp -= 1;
                            }
                        }
                        NodeStatus::Failure => {
                            self.nodes[node_idx].running_child = 0;
                            last_result = NodeStatus::Failure;
                            sp -= 1;
                        }
                        NodeStatus::Running => {
                            self.nodes[node_idx].running_child = frame.child_pos;
                            last_result = NodeStatus::Running;
                            sp -= 1;
                        }
                    },
                    NodeKind::Selector {
                        first_child,
                        child_count,
                    } => match last_result {
                        NodeStatus::Failure => {
                            let next_pos = frame.child_pos + 1;
                            if next_pos < child_count {
                                stack[sp - 1].child_pos = next_pos;
                                if sp >= MAX_DEPTH {
                                    return Err(BtError::MaxDepthExceeded);
                                }
                                let child =
                                    self.child_pool[first_child as usize + next_pos as usize];
                                stack[sp] = Frame {
                                    node_idx: child,
                                    phase: Phase::Enter,
                                    child_pos: 0,
                                };
                                sp += 1;
                            } else {
                                self.nodes[node_idx].running_child = 0;
                                last_result = NodeStatus::Failure;
                                sp -= 1;
                            }
                        }
                        NodeStatus::Success => {
                            self.nodes[node_idx].running_child = 0;
                            last_result = NodeStatus::Success;
                            sp -= 1;
                        }
                        NodeStatus::Running => {
                            self.nodes[node_idx].running_child = frame.child_pos;
                            last_result = NodeStatus::Running;
                            sp -= 1;
                        }
                    },
                    NodeKind::Inverter { .. } => {
                        last_result = match last_result {
                            NodeStatus::Success => NodeStatus::Failure,
                            NodeStatus::Failure => NodeStatus::Success,
                            NodeStatus::Running => NodeStatus::Running,
                        };
                        sp -= 1;
                    }
                    NodeKind::Repeat { child, count } => match last_result {
                        NodeStatus::Success => {
                            let next_prog = self.nodes[node_idx].repeat_progress.saturating_add(1);
                            if next_prog >= count {
                                self.nodes[node_idx].repeat_progress = 0;
                                last_result = NodeStatus::Success;
                                sp -= 1;
                            } else {
                                self.nodes[node_idx].repeat_progress = next_prog;
                                if sp >= MAX_DEPTH {
                                    return Err(BtError::MaxDepthExceeded);
                                }
                                stack[sp] = Frame {
                                    node_idx: child,
                                    phase: Phase::Enter,
                                    child_pos: 0,
                                };
                                sp += 1;
                            }
                        }
                        NodeStatus::Failure => {
                            self.nodes[node_idx].repeat_progress = 0;
                            last_result = NodeStatus::Failure;
                            sp -= 1;
                        }
                        NodeStatus::Running => {
                            last_result = NodeStatus::Running;
                            sp -= 1;
                        }
                    },
                    NodeKind::Cooldown { duration, .. } => match last_result {
                        NodeStatus::Running => {
                            last_result = NodeStatus::Running;
                            sp -= 1;
                        }
                        NodeStatus::Success | NodeStatus::Failure => {
                            if duration > 0 {
                                self.nodes[node_idx].cooldown_active = true;
                                self.nodes[node_idx].cooldown_until =
                                    sim_tick.saturating_add(duration);
                            }
                            sp -= 1;
                        }
                    },
                    NodeKind::Condition { .. } | NodeKind::Action { .. } => {
                        sp -= 1;
                    }
                },
            }
        }

        Ok(last_result)
    }
}

/// Evaluates one deterministic tick of `tree` against `blackboard` and `handler` at `sim_tick`.
pub fn tick(
    tree: &mut BehaviorTree,
    blackboard: &mut Blackboard,
    handler: &mut impl ActionHandler,
    sim_tick: u32,
) -> Result<NodeStatus, BtError> {
    tree.tick(blackboard, handler, sim_tick)
}

fn write_u32_le(dst: &mut [u8], val: u32) {
    let le = val.to_le_bytes();
    dst[0] = le[0];
    dst[1] = le[1];
    dst[2] = le[2];
    dst[3] = le[3];
}

fn read_u32_le(src: &[u8]) -> u32 {
    u32::from_le_bytes([src[0], src[1], src[2], src[3]])
}

/// Encodes a validated [`BehaviorTree`] into canonical `GBT1` little-endian binary format
/// with a trailing SHA-256 checksum.
pub fn encode_tree(tree: &BehaviorTree, out: &mut [u8]) -> Result<usize, BtError> {
    if !tree.validated {
        return Err(BtError::TreeNotValidated);
    }
    let nc = tree.node_count as usize;
    let cp = tree.child_pool_len as usize;
    validate_node_count(nc)?;
    if cp > MAX_CHILD_POOL {
        return Err(BtError::ChildPoolExceeded);
    }

    let payload_len = HEADER_BYTES + cp + nc * NODE_RECORD_BYTES;
    let total_len = payload_len + CHECKSUM_BYTES;
    if out.len() < total_len {
        return Err(BtError::BufferTooSmall);
    }

    out[0] = SNAPSHOT_MAGIC[0];
    out[1] = SNAPSHOT_MAGIC[1];
    out[2] = SNAPSHOT_MAGIC[2];
    out[3] = SNAPSHOT_MAGIC[3];
    out[4] = SNAPSHOT_VERSION;
    out[5] = tree.node_count;
    out[6] = tree.root;
    out[7] = tree.child_pool_len;

    let mut cursor = HEADER_BYTES;
    let mut i = 0usize;
    while i < cp {
        out[cursor + i] = tree.child_pool[i];
        i += 1;
    }
    cursor += cp;

    let mut n = 0usize;
    while n < nc {
        let node = &tree.nodes[n];
        let rec = &mut out[cursor..cursor + NODE_RECORD_BYTES];
        match node.kind {
            NodeKind::Sequence {
                first_child,
                child_count,
            } => {
                rec[0] = 0;
                rec[1] = first_child;
                rec[2] = child_count;
                rec[3] = node.running_child;
                write_u32_le(&mut rec[4..8], 0);
                write_u32_le(&mut rec[8..12], 0);
            }
            NodeKind::Selector {
                first_child,
                child_count,
            } => {
                rec[0] = 1;
                rec[1] = first_child;
                rec[2] = child_count;
                rec[3] = node.running_child;
                write_u32_le(&mut rec[4..8], 0);
                write_u32_le(&mut rec[8..12], 0);
            }
            NodeKind::Inverter { child } => {
                rec[0] = 2;
                rec[1] = child;
                rec[2] = 0;
                rec[3] = 0;
                write_u32_le(&mut rec[4..8], 0);
                write_u32_le(&mut rec[8..12], 0);
            }
            NodeKind::Repeat { child, count } => {
                rec[0] = 3;
                rec[1] = child;
                rec[2] = 0;
                rec[3] = 0;
                write_u32_le(&mut rec[4..8], count as u32);
                write_u32_le(&mut rec[8..12], node.repeat_progress as u32);
            }
            NodeKind::Cooldown { child, duration } => {
                rec[0] = 4;
                rec[1] = child;
                rec[2] = 0;
                rec[3] = u8::from(node.cooldown_active);
                write_u32_le(&mut rec[4..8], duration);
                write_u32_le(&mut rec[8..12], node.cooldown_until);
            }
            NodeKind::Condition { key, op, rhs } => {
                rec[0] = 5;
                rec[1] = key;
                rec[2] = op.as_u8();
                rec[3] = 0;
                write_u32_le(&mut rec[4..8], rhs as u32);
                write_u32_le(&mut rec[8..12], 0);
            }
            NodeKind::Action { action_id } => {
                rec[0] = 6;
                rec[1] = 0;
                rec[2] = 0;
                rec[3] = 0;
                write_u32_le(&mut rec[4..8], action_id);
                write_u32_le(&mut rec[8..12], 0);
            }
        }
        cursor += NODE_RECORD_BYTES;
        n += 1;
    }

    let digest = sha256(&out[..payload_len]);
    let mut d = 0usize;
    while d < CHECKSUM_BYTES {
        out[payload_len + d] = digest[d];
        d += 1;
    }

    Ok(total_len)
}

/// Decodes a canonical `GBT1` snapshot into `out`.
///
/// On any error (length, magic, version, checksum, corrupt field, or structural cycle/depth
/// validation failure), `out` is left completely untouched.
pub fn decode_tree(bytes: &[u8], out: &mut BehaviorTree) -> Result<(), BtError> {
    validate_snapshot_len(bytes.len())?;

    if bytes[0] != SNAPSHOT_MAGIC[0]
        || bytes[1] != SNAPSHOT_MAGIC[1]
        || bytes[2] != SNAPSHOT_MAGIC[2]
        || bytes[3] != SNAPSHOT_MAGIC[3]
    {
        return Err(BtError::InvalidSnapshotMagic);
    }
    if bytes[4] != SNAPSHOT_VERSION {
        return Err(BtError::InvalidSnapshotVersion);
    }

    let nc = bytes[5] as usize;
    let root = bytes[6];
    let cp = bytes[7] as usize;
    validate_node_count(nc)?;
    if cp > MAX_CHILD_POOL {
        return Err(BtError::ChildPoolExceeded);
    }

    let payload_len = HEADER_BYTES + cp + nc * NODE_RECORD_BYTES;
    let expected_len = payload_len + CHECKSUM_BYTES;
    if bytes.len() != expected_len {
        return Err(BtError::InvalidSnapshotLength);
    }

    let computed = sha256(&bytes[..payload_len]);
    let mut diff = 0u8;
    let mut d = 0usize;
    while d < CHECKSUM_BYTES {
        diff |= computed[d] ^ bytes[payload_len + d];
        d += 1;
    }
    if diff != 0 {
        return Err(BtError::ChecksumMismatch);
    }

    let mut tmp = BehaviorTree::new();
    tmp.node_count = nc as u8;
    tmp.root = root;
    tmp.child_pool_len = cp as u8;

    let mut cursor = HEADER_BYTES;
    let mut i = 0usize;
    while i < cp {
        tmp.child_pool[i] = bytes[cursor + i];
        i += 1;
    }
    cursor += cp;

    let mut n = 0usize;
    while n < nc {
        let rec = &bytes[cursor..cursor + NODE_RECORD_BYTES];
        let tag = rec[0];
        let a = rec[1];
        let b = rec[2];
        let rflags = rec[3];
        let param = read_u32_le(&rec[4..8]);
        let rstate = read_u32_le(&rec[8..12]);

        let node = match tag {
            0 => {
                if param != 0 || rstate != 0 || rflags >= b {
                    return Err(BtError::CorruptSnapshotData);
                }
                BtNode {
                    kind: NodeKind::Sequence {
                        first_child: a,
                        child_count: b,
                    },
                    running_child: rflags,
                    repeat_progress: 0,
                    cooldown_active: false,
                    cooldown_until: 0,
                }
            }
            1 => {
                if param != 0 || rstate != 0 || rflags >= b {
                    return Err(BtError::CorruptSnapshotData);
                }
                BtNode {
                    kind: NodeKind::Selector {
                        first_child: a,
                        child_count: b,
                    },
                    running_child: rflags,
                    repeat_progress: 0,
                    cooldown_active: false,
                    cooldown_until: 0,
                }
            }
            2 => {
                if b != 0 || rflags != 0 || param != 0 || rstate != 0 {
                    return Err(BtError::CorruptSnapshotData);
                }
                BtNode::default_with_kind(NodeKind::Inverter { child: a })
            }
            3 => {
                if b != 0 || rflags != 0 || param == 0 || param > u16::MAX as u32 {
                    return Err(BtError::CorruptSnapshotData);
                }
                if rstate >= param {
                    return Err(BtError::CorruptSnapshotData);
                }
                BtNode {
                    kind: NodeKind::Repeat {
                        child: a,
                        count: param as u16,
                    },
                    running_child: 0,
                    repeat_progress: rstate as u16,
                    cooldown_active: false,
                    cooldown_until: 0,
                }
            }
            4 => {
                if b != 0 || rflags > 1 {
                    return Err(BtError::CorruptSnapshotData);
                }
                BtNode {
                    kind: NodeKind::Cooldown {
                        child: a,
                        duration: param,
                    },
                    running_child: 0,
                    repeat_progress: 0,
                    cooldown_active: rflags == 1,
                    cooldown_until: rstate,
                }
            }
            5 => {
                if rflags != 0 || rstate != 0 {
                    return Err(BtError::CorruptSnapshotData);
                }
                let op = CompareOp::from_u8(b)?;
                BtNode::default_with_kind(NodeKind::Condition {
                    key: a,
                    op,
                    rhs: param as i32,
                })
            }
            6 => {
                if a != 0 || b != 0 || rflags != 0 || rstate != 0 {
                    return Err(BtError::CorruptSnapshotData);
                }
                BtNode::default_with_kind(NodeKind::Action { action_id: param })
            }
            _ => return Err(BtError::InvalidNodeKind),
        };

        tmp.nodes[n] = node;
        cursor += NODE_RECORD_BYTES;
        n += 1;
    }

    tmp.validate()?;
    *out = tmp;
    Ok(())
}

/// Decodes a `GBT1` snapshot into a fresh [`BehaviorTree`].
pub fn from_snapshot(bytes: &[u8]) -> Result<BehaviorTree, BtError> {
    let mut tree = BehaviorTree::new();
    decode_tree(bytes, &mut tree)?;
    Ok(tree)
}

/// Computes the canonical SHA-256 digest of `tree`.
pub fn tree_digest(tree: &BehaviorTree) -> [u8; 32] {
    let mut buf = [0u8; MAX_SNAPSHOT_BYTES];
    match encode_tree(tree, &mut buf) {
        Ok(len) => sha256(&buf[..len]),
        Err(_) => sha256(b"behavior-tree2d:unvalidated"),
    }
}
