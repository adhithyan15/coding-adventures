//! General DAG Audio/MIDI/Sidechain routing graph, deterministic iterative
//! Kahn topological sort, and exact longest-path PDC solver (`AUD08`).
//!
//! ```text
//!   Node u (own_latency L(u))
//!     ├── Audio/Midi/Sidechain edge (u -> v) ──► branch_delay = A(v) - (A(u) + L(u))
//!     └── Sink node s (out_degree == 0)      ──► sink_delay   = L_graph - (A(s) + L(s))
//! ```
//!
//! ## Zero-CVE Structural Guarantees
//!
//! - **Zero recursion (CWE-674)**: Cycle checking (`add_edge`), topological
//!   sorting (`compile`), and PDC longest-path propagation are 100% iterative.
//! - **Zero `O(N^2)` full-graph clones**: Incremental edits (`add_node`,
//!   `remove_node`, `add_edge`, `remove_edge`, `set_node_latency`) validate
//!   reachability and bounds in-place using compact index arrays (`<= MAX_NODES`)
//!   without cloning node payloads, port lists, or edge vectors.
//! - **Deterministic Kahn tie-breaking**: Zero-indegree nodes are popped from a
//!   min-heap (`BinaryHeap<Reverse<(NodeId, usize)>>`), so topological order is
//!   uniquely determined by ascending [`NodeId`] regardless of edge insertion order.
//! - **Transactional atomicity & `WorkBudget`**: Every mutation validates bounds,
//!   port compatibility, and acyclicity before modifying graph state, while spent
//!   [`WorkBudget`] units are permanently deducted even on `Err`.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::budget::WorkBudget;
use crate::error::{
    validate_channel_count, AllocTracker, RoutingError, MAX_LABEL_BYTES, MAX_LATENCY_SAMPLES,
    MAX_PORTS_PER_NODE,
};
use crate::warrant_ops::{
    advance_pdc_latency_u64, compute_branch_delay_u64, validate_edge_budget_u64,
    validate_node_budget_u64, validate_topo_step_u64,
};

/// Signal type carried by a node port or routing edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PortKind {
    /// Multichannel audio stream.
    Audio,
    /// Sample-aligned MIDI event stream.
    Midi,
    /// Sidechain detector / modulation feed (accepts `Sidechain` or `Audio` sources).
    Sidechain,
}

/// Direction of a port on a routing node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PortDirection {
    /// Consumes an incoming signal edge.
    Input,
    /// Produces an outgoing signal edge.
    Output,
}

/// Stable identifier of a node inside [`RoutingGraph`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub u32);

/// Zero-based port index within a node's port table (`0..ports.len()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PortId(pub u32);

/// Stable identifier of a directed edge inside [`RoutingGraph`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EdgeId(pub u64);

/// Port declaration on a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortSpec {
    /// Port label (`1..=MAX_LABEL_BYTES` UTF-8 bytes).
    pub name: String,
    /// Signal kind (`Audio`, `Midi`, `Sidechain`).
    pub kind: PortKind,
    /// Signal direction (`Input` or `Output`).
    pub direction: PortDirection,
    /// Channel count (`1..=MAX_CHANNELS`).
    pub channels: usize,
}

impl PortSpec {
    /// Construct and validate a [`PortSpec`].
    pub fn new(
        name: impl Into<String>,
        kind: PortKind,
        direction: PortDirection,
        channels: usize,
    ) -> Result<Self, RoutingError> {
        let name = name.into();
        if name.is_empty() || name.len() > MAX_LABEL_BYTES {
            return Err(RoutingError::InvalidParameter {
                field: "port.name",
                reason: format!("port name length must be in 1..={MAX_LABEL_BYTES}"),
            });
        }
        let channels = validate_channel_count(channels)?;
        Ok(Self {
            name,
            kind,
            direction,
            channels,
        })
    }

    /// Convenience constructor for an audio input port.
    pub fn audio_in(name: impl Into<String>, channels: usize) -> Result<Self, RoutingError> {
        Self::new(name, PortKind::Audio, PortDirection::Input, channels)
    }

    /// Convenience constructor for an audio output port.
    pub fn audio_out(name: impl Into<String>, channels: usize) -> Result<Self, RoutingError> {
        Self::new(name, PortKind::Audio, PortDirection::Output, channels)
    }

    /// Convenience constructor for a 1-channel MIDI input port.
    pub fn midi_in(name: impl Into<String>) -> Result<Self, RoutingError> {
        Self::new(name, PortKind::Midi, PortDirection::Input, 1)
    }

    /// Convenience constructor for a 1-channel MIDI output port.
    pub fn midi_out(name: impl Into<String>) -> Result<Self, RoutingError> {
        Self::new(name, PortKind::Midi, PortDirection::Output, 1)
    }

    /// Convenience constructor for a sidechain input port.
    pub fn sidechain_in(name: impl Into<String>, channels: usize) -> Result<Self, RoutingError> {
        Self::new(name, PortKind::Sidechain, PortDirection::Input, channels)
    }

    /// Convenience constructor for a sidechain output port.
    pub fn sidechain_out(name: impl Into<String>, channels: usize) -> Result<Self, RoutingError> {
        Self::new(name, PortKind::Sidechain, PortDirection::Output, channels)
    }
}

/// Specification used to insert a node into [`RoutingGraph`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeSpec {
    /// Human-readable node label (`1..=MAX_LABEL_BYTES`).
    pub label: String,
    /// Intrinsic processing latency of this node in samples (`0..=MAX_LATENCY_SAMPLES`).
    pub latency_samples: u64,
    /// Declared input and output ports (`<= MAX_PORTS_PER_NODE`).
    pub ports: Vec<PortSpec>,
}

impl NodeSpec {
    /// Construct and validate a [`NodeSpec`].
    pub fn new(
        label: impl Into<String>,
        latency_samples: u64,
        ports: Vec<PortSpec>,
    ) -> Result<Self, RoutingError> {
        let label = label.into();
        if label.is_empty() || label.len() > MAX_LABEL_BYTES {
            return Err(RoutingError::InvalidParameter {
                field: "node.label",
                reason: format!("node label length must be in 1..={MAX_LABEL_BYTES}"),
            });
        }
        if latency_samples > MAX_LATENCY_SAMPLES {
            return Err(RoutingError::LimitExceeded {
                limit: "MAX_LATENCY_SAMPLES",
                actual: latency_samples,
                max: MAX_LATENCY_SAMPLES,
            });
        }
        if ports.len() > MAX_PORTS_PER_NODE {
            return Err(RoutingError::LimitExceeded {
                limit: "MAX_PORTS_PER_NODE",
                actual: ports.len() as u64,
                max: MAX_PORTS_PER_NODE as u64,
            });
        }
        for p in &ports {
            let _ = PortSpec::new(p.name.clone(), p.kind, p.direction, p.channels)?;
        }
        Ok(Self {
            label,
            latency_samples,
            ports,
        })
    }
}

/// Validated directed edge stored in [`RoutingGraph`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeSpec {
    /// Unique edge identifier.
    pub id: EdgeId,
    /// Source node ID.
    pub src_node: NodeId,
    /// Output port index on `src_node`.
    pub src_port: PortId,
    /// Destination node ID.
    pub dst_node: NodeId,
    /// Input port index on `dst_node`.
    pub dst_port: PortId,
    /// Effective signal kind carried on this edge (`Audio`, `Midi`, or `Sidechain`).
    pub kind: PortKind,
}

/// Stored node record exposed via read-only accessors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeRecord {
    /// Node identifier.
    pub id: NodeId,
    /// Node label.
    pub label: String,
    /// Intrinsic node latency in samples.
    pub latency_samples: u64,
    /// Node port specifications.
    pub ports: Vec<PortSpec>,
    outgoing_edges: Vec<usize>,
    incoming_edges: Vec<usize>,
    alloc_bytes: usize,
}

impl NodeRecord {
    /// Declared ports on this node.
    #[inline]
    pub fn ports(&self) -> &[PortSpec] {
        &self.ports
    }
}

/// Computed PDC latency record for one node in a compiled [`RoutingPlan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdcNodeLatency {
    /// Node identifier.
    pub node_id: NodeId,
    /// Zero-based topological rank in `RoutingPlan::topo_order`.
    pub topo_rank: usize,
    /// Intrinsic latency of this node (`L(u)`).
    pub own_latency_samples: u64,
    /// Longest-path arrival latency at this node's inputs (`A(u)`).
    pub arrival_latency_samples: u64,
    /// Cumulative output latency (`O(u) = A(u) + L(u)`).
    pub output_latency_samples: u64,
    /// Compensation delay required on sink outputs (`L_graph - O(u)` if sink, else `0`).
    pub sink_delay_samples: u64,
    /// True when the node has zero outgoing edges.
    pub is_sink: bool,
}

/// Computed PDC delay-line compensation for one edge in a compiled [`RoutingPlan`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PdcEdgeDelay {
    /// Edge identifier.
    pub edge_id: EdgeId,
    /// Source node ID.
    pub src_node: NodeId,
    /// Destination node ID.
    pub dst_node: NodeId,
    /// Effective signal kind carried by the edge.
    pub kind: PortKind,
    /// Source output arrival (`A(src) + L(src)`).
    pub edge_arrival_samples: u64,
    /// Destination arrival (`A(dst)`).
    pub target_arrival_samples: u64,
    /// Delay-line samples needed on this branch (`A(dst) - (A(src) + L(src))`).
    pub branch_delay_samples: u64,
}

/// Compiled deterministic topological execution order and exact PDC solution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingPlan {
    /// Deterministic topological execution order (min `NodeId` tie-breaking).
    pub topo_order: Vec<NodeId>,
    /// Total graph latency (`max O(u)` across all nodes).
    pub total_latency_samples: u64,
    /// Per-node PDC latency summaries (in `topo_order` sequence).
    pub node_latencies: Vec<PdcNodeLatency>,
    /// Per-edge PDC branch compensation delays.
    pub edge_delays: Vec<PdcEdgeDelay>,
}

impl RoutingPlan {
    /// Look up the compiled [`PdcNodeLatency`] for `node_id`.
    pub fn node_latency(&self, node_id: NodeId) -> Option<&PdcNodeLatency> {
        self.node_latencies.iter().find(|n| n.node_id == node_id)
    }

    /// Look up the compiled [`PdcEdgeDelay`] for `edge_id`.
    pub fn edge_delay(&self, edge_id: EdgeId) -> Option<&PdcEdgeDelay> {
        self.edge_delays.iter().find(|e| e.edge_id == edge_id)
    }
}

/// Headless Audio/MIDI/Sidechain DAG routing graph with incremental validation,
/// iterative cycle rejection, and exact longest-path PDC compilation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoutingGraph {
    nodes: Vec<NodeRecord>,
    edges: Vec<EdgeSpec>,
    next_node_id: u32,
    next_edge_id: u64,
    alloc: AllocTracker,
    dirty: bool,
    cached_plan: Option<RoutingPlan>,
}

impl RoutingGraph {
    /// Create an empty [`RoutingGraph`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Active node count (`<= MAX_NODES`).
    #[inline]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Active edge count (`<= MAX_EDGES`).
    #[inline]
    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    /// Cumulative tracked heap allocation bytes across nodes, ports, and edges.
    #[inline]
    pub const fn allocated_bytes(&self) -> usize {
        self.alloc.allocated_bytes()
    }

    /// Whether the graph changed since the last successful [`Self::compile`].
    #[inline]
    pub const fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Most recently compiled [`RoutingPlan`], if clean or already compiled.
    #[inline]
    pub fn cached_plan(&self) -> Option<&RoutingPlan> {
        self.cached_plan.as_ref()
    }

    /// Look up a node by [`NodeId`] via binary search (`O(log N)`).
    pub fn node(&self, id: NodeId) -> Option<&NodeRecord> {
        self.node_index(id).map(|idx| &self.nodes[idx])
    }

    /// Read-only slice of active edges.
    #[inline]
    pub fn edges(&self) -> &[EdgeSpec] {
        &self.edges
    }

    /// Look up an edge by [`EdgeId`].
    pub fn edge(&self, id: EdgeId) -> Option<&EdgeSpec> {
        self.edges.iter().find(|e| e.id == id)
    }

    #[inline]
    fn node_index(&self, id: NodeId) -> Option<usize> {
        self.nodes.binary_search_by_key(&id, |n| n.id).ok()
    }

    /// Insert a validated node without cloning existing nodes or edges.
    pub fn add_node(
        &mut self,
        spec: NodeSpec,
        budget: &mut WorkBudget,
    ) -> Result<NodeId, RoutingError> {
        let _ = validate_node_budget_u64(self.nodes.len() as u64, 1)?;
        let validated = NodeSpec::new(spec.label, spec.latency_samples, spec.ports)?;
        let work_units = (validated.ports.len() as u64).max(1);
        budget.check_available(work_units)?;

        let node_id_raw = self.next_node_id;
        let next_id = node_id_raw
            .checked_add(1)
            .ok_or(RoutingError::ArithmeticOverflow {
                context: "next_node_id",
            })?;

        let port_bytes = validated
            .ports
            .iter()
            .try_fold(0usize, |acc, p| {
                acc.checked_add(std::mem::size_of::<PortSpec>() + p.name.len())
            })
            .ok_or(RoutingError::ArithmeticOverflow {
                context: "node port bytes",
            })?;
        let node_bytes = std::mem::size_of::<NodeRecord>()
            .checked_add(validated.label.len())
            .and_then(|b| b.checked_add(port_bytes))
            .ok_or(RoutingError::ArithmeticOverflow {
                context: "node allocation bytes",
            })?;
        self.alloc.reserve(node_bytes)?;
        budget.charge(work_units)?;

        let id = NodeId(node_id_raw);
        self.next_node_id = next_id;
        self.nodes.push(NodeRecord {
            id,
            label: validated.label,
            latency_samples: validated.latency_samples,
            ports: validated.ports,
            outgoing_edges: Vec::new(),
            incoming_edges: Vec::new(),
            alloc_bytes: node_bytes,
        });
        self.dirty = true;
        Ok(id)
    }

    /// Update a node's intrinsic processing latency atomically.
    pub fn set_node_latency(
        &mut self,
        node_id: NodeId,
        latency_samples: u64,
    ) -> Result<(), RoutingError> {
        if latency_samples > MAX_LATENCY_SAMPLES {
            return Err(RoutingError::LimitExceeded {
                limit: "MAX_LATENCY_SAMPLES",
                actual: latency_samples,
                max: MAX_LATENCY_SAMPLES,
            });
        }
        let idx = self
            .node_index(node_id)
            .ok_or(RoutingError::NotFound {
                kind: "node",
                id: node_id.0 as u64,
            })?;
        self.nodes[idx].latency_samples = latency_samples;
        self.dirty = true;
        Ok(())
    }

    /// Add a typed directed edge `(src_node:src_port -> dst_node:dst_port)`.
    ///
    /// Performs upfront budget checks, port compatibility checks, duplicate edge
    /// detection, and an iterative reachability check (`dst_node ->* src_node`)
    /// without cloning the graph.
    pub fn add_edge(
        &mut self,
        src_node: NodeId,
        src_port: PortId,
        dst_node: NodeId,
        dst_port: PortId,
        budget: &mut WorkBudget,
    ) -> Result<EdgeId, RoutingError> {
        let _ = validate_edge_budget_u64(self.edges.len() as u64, 1)?;
        budget.check_available(1)?;

        let src_idx = self.node_index(src_node).ok_or(RoutingError::NotFound {
            kind: "node",
            id: src_node.0 as u64,
        })?;
        let dst_idx = self.node_index(dst_node).ok_or(RoutingError::NotFound {
            kind: "node",
            id: dst_node.0 as u64,
        })?;

        let src_port_spec = self.nodes[src_idx]
            .ports
            .get(src_port.0 as usize)
            .ok_or(RoutingError::NotFound {
                kind: "port",
                id: src_port.0 as u64,
            })?;
        let dst_port_spec = self.nodes[dst_idx]
            .ports
            .get(dst_port.0 as usize)
            .ok_or(RoutingError::NotFound {
                kind: "port",
                id: dst_port.0 as u64,
            })?;

        let edge_kind = validate_port_connection(src_port_spec, dst_port_spec)?;

        if src_node == dst_node {
            budget.charge(1)?;
            return Err(RoutingError::CycleDetected {
                source: src_node.0 as u64,
                target: dst_node.0 as u64,
            });
        }

        for &e_idx in &self.nodes[src_idx].outgoing_edges {
            budget.charge(1)?;
            let e = &self.edges[e_idx];
            if e.src_port == src_port && e.dst_node == dst_node && e.dst_port == dst_port {
                return Err(RoutingError::DuplicateEdge {
                    source: src_node.0 as u64,
                    source_port: src_port.0,
                    target: dst_node.0 as u64,
                    target_port: dst_port.0,
                });
            }
        }

        // Iterative reachability from dst_idx to src_idx: if dst can already
        // reach src, adding src -> dst would close a directed cycle.
        if self.is_reachable_iterative(dst_idx, src_idx, budget)? {
            return Err(RoutingError::CycleDetected {
                source: src_node.0 as u64,
                target: dst_node.0 as u64,
            });
        }

        let edge_id_raw = self.next_edge_id;
        let next_edge_id =
            edge_id_raw
                .checked_add(1)
                .ok_or(RoutingError::ArithmeticOverflow {
                    context: "next_edge_id",
                })?;

        // Account for EdgeSpec + two adjacency index entries.
        let edge_bytes = std::mem::size_of::<EdgeSpec>() + 2 * std::mem::size_of::<usize>();
        self.alloc.reserve(edge_bytes)?;

        let edge_idx = self.edges.len();
        let id = EdgeId(edge_id_raw);
        self.next_edge_id = next_edge_id;
        self.edges.push(EdgeSpec {
            id,
            src_node,
            src_port,
            dst_node,
            dst_port,
            kind: edge_kind,
        });
        self.nodes[src_idx].outgoing_edges.push(edge_idx);
        self.nodes[dst_idx].incoming_edges.push(edge_idx);
        self.dirty = true;
        Ok(id)
    }

    /// Remove a directed edge by [`EdgeId`] atomically while charging `budget`
    /// per scanned edge and endpoint adjacency repair.
    pub fn remove_edge(
        &mut self,
        edge_id: EdgeId,
        budget: &mut WorkBudget,
    ) -> Result<(), RoutingError> {
        budget.check_available(1)?;
        let mut found_pos: Option<usize> = None;
        for (idx, e) in self.edges.iter().enumerate() {
            budget.charge(1)?;
            if e.id == edge_id {
                found_pos = Some(idx);
                break;
            }
        }
        let pos = found_pos.ok_or(RoutingError::NotFound {
            kind: "edge",
            id: edge_id.0,
        })?;
        let repair_work = self.edge_removal_repair_cost(pos).max(1);
        budget.check_available(repair_work)?;
        budget.charge(repair_work)?;
        self.remove_edge_at_index(pos);
        self.dirty = true;
        Ok(())
    }

    /// Remove a node and all its incident edges atomically without cloning
    /// remaining nodes or performing `O(E^2)` linear edge scans.
    ///
    /// Computes and charges the full incident-edge and node removal work
    /// upfront **before** mutating `self.edges`, `self.nodes`, or `self.dirty`.
    pub fn remove_node(
        &mut self,
        node_id: NodeId,
        budget: &mut WorkBudget,
    ) -> Result<(), RoutingError> {
        budget.check_available(1)?;
        budget.charge(1)?;
        let idx = self.node_index(node_id).ok_or(RoutingError::NotFound {
            kind: "node",
            id: node_id.0 as u64,
        })?;

        // Collect all incident edge indices sorted descending and deduplicated
        // so `swap_remove` never shifts an index still awaiting removal.
        let mut incident: Vec<usize> = Vec::with_capacity(
            self.nodes[idx].outgoing_edges.len() + self.nodes[idx].incoming_edges.len(),
        );
        incident.extend_from_slice(&self.nodes[idx].outgoing_edges);
        incident.extend_from_slice(&self.nodes[idx].incoming_edges);
        incident.sort_unstable_by(|a, b| b.cmp(a));
        incident.dedup();

        // Compute upper-bound repair work (1 per edge + endpoint adjacency scans
        // + node-array shift) and check+charge ALL of it before any mutation.
        let mut mutation_work = (self.nodes.len() - idx) as u64;
        for &e_idx in &incident {
            let repair = self.edge_removal_repair_cost(e_idx);
            mutation_work = mutation_work
                .checked_add(1 + repair)
                .ok_or(RoutingError::ArithmeticOverflow {
                    context: "remove_node work cost",
                })?;
        }
        budget.check_available(mutation_work)?;
        budget.charge(mutation_work)?;

        for e_idx in incident {
            self.remove_edge_at_index(e_idx);
        }

        let removed = self.nodes.remove(idx);
        self.alloc.release(removed.alloc_bytes);
        self.dirty = true;
        Ok(())
    }

    fn edge_removal_repair_cost(&self, edge_idx: usize) -> u64 {
        let edge = &self.edges[edge_idx];
        let mut cost = 0_u64;
        if let Some(src_idx) = self.node_index(edge.src_node) {
            cost += self.nodes[src_idx].outgoing_edges.len() as u64;
        }
        if let Some(dst_idx) = self.node_index(edge.dst_node) {
            cost += self.nodes[dst_idx].incoming_edges.len() as u64;
        }
        let last_idx = self.edges.len().saturating_sub(1);
        if edge_idx < last_idx {
            let moved = &self.edges[last_idx];
            if let Some(src_idx) = self.node_index(moved.src_node) {
                cost += self.nodes[src_idx].outgoing_edges.len() as u64;
            }
            if let Some(dst_idx) = self.node_index(moved.dst_node) {
                cost += self.nodes[dst_idx].incoming_edges.len() as u64;
            }
        }
        cost
    }

    fn remove_edge_at_index(&mut self, edge_idx: usize) {
        let removed = self.edges.swap_remove(edge_idx);
        if let Some(src_idx) = self.node_index(removed.src_node) {
            self.nodes[src_idx]
                .outgoing_edges
                .retain(|&idx| idx != edge_idx);
        }
        if let Some(dst_idx) = self.node_index(removed.dst_node) {
            self.nodes[dst_idx]
                .incoming_edges
                .retain(|&idx| idx != edge_idx);
        }
        // If `swap_remove` moved the former last edge into `edge_idx`, repair
        // its two endpoint adjacency index entries.
        if edge_idx < self.edges.len() {
            let old_idx = self.edges.len();
            let moved = self.edges[edge_idx];
            if let Some(src_idx) = self.node_index(moved.src_node) {
                for slot in &mut self.nodes[src_idx].outgoing_edges {
                    if *slot == old_idx {
                        *slot = edge_idx;
                    }
                }
            }
            if let Some(dst_idx) = self.node_index(moved.dst_node) {
                for slot in &mut self.nodes[dst_idx].incoming_edges {
                    if *slot == old_idx {
                        *slot = edge_idx;
                    }
                }
            }
        }
        let edge_bytes = std::mem::size_of::<EdgeSpec>() + 2 * std::mem::size_of::<usize>();
        self.alloc.release(edge_bytes);
    }

    fn is_reachable_iterative(
        &self,
        start_idx: usize,
        goal_idx: usize,
        budget: &mut WorkBudget,
    ) -> Result<bool, RoutingError> {
        let n = self.nodes.len();
        let mut visited = vec![false; n];
        let mut stack = Vec::with_capacity(16.min(n));
        visited[start_idx] = true;
        stack.push(start_idx);

        while let Some(cur_idx) = stack.pop() {
            budget.charge(1)?;
            if cur_idx == goal_idx {
                return Ok(true);
            }
            for &e_idx in &self.nodes[cur_idx].outgoing_edges {
                budget.charge(1)?;
                let next_node = self.edges[e_idx].dst_node;
                let next_idx = self.node_index(next_node).ok_or(RoutingError::NotFound {
                    kind: "node",
                    id: next_node.0 as u64,
                })?;
                if next_idx == goal_idx {
                    return Ok(true);
                }
                if !visited[next_idx] {
                    visited[next_idx] = true;
                    stack.push(next_idx);
                }
            }
        }
        Ok(false)
    }

    /// Compile the deterministic iterative Kahn topological order and exact
    /// longest-path PDC latency solution.
    ///
    /// Returns the cached [`RoutingPlan`] directly in `O(1)` when clean; when
    /// dirty, validates upfront `WorkBudget`, runs iterative Kahn's algorithm
    /// with min-`NodeId` tie-breaking, solves longest-path arrival/output/branch
    /// latencies in checked `u64`/`u128` arithmetic, and caches the result.
    pub fn compile(&mut self, budget: &mut WorkBudget) -> Result<&RoutingPlan, RoutingError> {
        if !self.dirty {
            if let Some(ref plan) = self.cached_plan {
                budget.charge(1)?;
                return Ok(plan);
            }
        }

        let n = self.nodes.len();
        let m = self.edges.len();
        let needed = (3 * (n as u64))
            .checked_add(2 * (m as u64))
            .ok_or(RoutingError::ArithmeticOverflow {
                context: "compile work cost",
            })?
            .max(1);
        budget.check_available(needed)?;

        if n == 0 {
            budget.charge(1)?;
            let plan = RoutingPlan {
                topo_order: Vec::new(),
                total_latency_samples: 0,
                node_latencies: Vec::new(),
                edge_delays: Vec::new(),
            };
            self.cached_plan = Some(plan);
            self.dirty = false;
            return Ok(self.cached_plan.as_ref().expect("just set"));
        }

        let mut indegree: Vec<u64> = Vec::with_capacity(n);
        let mut heap: BinaryHeap<Reverse<(NodeId, usize)>> = BinaryHeap::new();
        for (idx, node) in self.nodes.iter().enumerate() {
            let deg = node.incoming_edges.len() as u64;
            indegree.push(deg);
            if deg == 0 {
                heap.push(Reverse((node.id, idx)));
            }
        }

        let mut topo_order: Vec<NodeId> = Vec::with_capacity(n);
        let mut topo_indices: Vec<usize> = Vec::with_capacity(n);
        let mut rank_of_idx: Vec<usize> = vec![0; n];
        let mut arrival_of_idx: Vec<u64> = vec![0; n];

        let mut rank = 0_u64;
        while let Some(Reverse((node_id, u_idx))) = heap.pop() {
            budget.charge(1)?;
            let own_lat = self.nodes[u_idx].latency_samples;
            let u_output_lat = advance_pdc_latency_u64(arrival_of_idx[u_idx], own_lat)?.samples;

            rank_of_idx[u_idx] = rank as usize;
            topo_order.push(node_id);
            topo_indices.push(u_idx);

            for &e_idx in &self.nodes[u_idx].outgoing_edges {
                budget.charge(1)?;
                let edge = &self.edges[e_idx];
                let v_idx = self.node_index(edge.dst_node).ok_or(RoutingError::NotFound {
                    kind: "node",
                    id: edge.dst_node.0 as u64,
                })?;

                // Longest-path arrival update: A(v) = max(A(v), A(u) + L(u)).
                if u_output_lat > arrival_of_idx[v_idx] {
                    arrival_of_idx[v_idx] = u_output_lat;
                }

                let step = validate_topo_step_u64(indegree[v_idx], rank, n as u64)?;
                indegree[v_idx] = step.next_indegree;
                if step.next_indegree == 0 {
                    heap.push(Reverse((self.nodes[v_idx].id, v_idx)));
                }
            }

            rank = rank
                .checked_add(1)
                .ok_or(RoutingError::ArithmeticOverflow {
                    context: "topological rank",
                })?;
        }

        if topo_order.len() != n {
            return Err(RoutingError::CycleDetected {
                source: 0,
                target: 0,
            });
        }

        let mut output_of_idx: Vec<u64> = vec![0; n];
        let mut total_latency_samples: u64 = 0;
        for &u_idx in &topo_indices {
            budget.charge(1)?;
            let out_lat =
                advance_pdc_latency_u64(arrival_of_idx[u_idx], self.nodes[u_idx].latency_samples)?
                    .samples;
            output_of_idx[u_idx] = out_lat;
            if out_lat > total_latency_samples {
                total_latency_samples = out_lat;
            }
        }

        let mut node_latencies = Vec::with_capacity(n);
        for &u_idx in &topo_indices {
            budget.charge(1)?;
            let node = &self.nodes[u_idx];
            let is_sink = node.outgoing_edges.is_empty();
            let sink_delay_samples = if is_sink {
                total_latency_samples
                    .checked_sub(output_of_idx[u_idx])
                    .ok_or(RoutingError::ArithmeticOverflow {
                        context: "sink delay subtraction",
                    })?
            } else {
                0
            };
            node_latencies.push(PdcNodeLatency {
                node_id: node.id,
                topo_rank: rank_of_idx[u_idx],
                own_latency_samples: node.latency_samples,
                arrival_latency_samples: arrival_of_idx[u_idx],
                output_latency_samples: output_of_idx[u_idx],
                sink_delay_samples,
                is_sink,
            });
        }

        let mut edge_delays = Vec::with_capacity(m);
        for edge in &self.edges {
            budget.charge(1)?;
            let src_idx = self.node_index(edge.src_node).ok_or(RoutingError::NotFound {
                kind: "node",
                id: edge.src_node.0 as u64,
            })?;
            let dst_idx = self.node_index(edge.dst_node).ok_or(RoutingError::NotFound {
                kind: "node",
                id: edge.dst_node.0 as u64,
            })?;
            let comp = compute_branch_delay_u64(
                arrival_of_idx[dst_idx],
                arrival_of_idx[src_idx],
                self.nodes[src_idx].latency_samples,
            )?;
            edge_delays.push(PdcEdgeDelay {
                edge_id: edge.id,
                src_node: edge.src_node,
                dst_node: edge.dst_node,
                kind: edge.kind,
                edge_arrival_samples: comp.edge_arrival,
                target_arrival_samples: arrival_of_idx[dst_idx],
                branch_delay_samples: comp.branch_delay,
            });
        }

        let plan = RoutingPlan {
            topo_order,
            total_latency_samples,
            node_latencies,
            edge_delays,
        };
        self.cached_plan = Some(plan);
        self.dirty = false;
        Ok(self.cached_plan.as_ref().expect("just set"))
    }
}

fn validate_port_connection(src: &PortSpec, dst: &PortSpec) -> Result<PortKind, RoutingError> {
    if src.direction != PortDirection::Output {
        return Err(RoutingError::PortMismatch {
            reason: format!("source port `{}` must be an Output port", src.name),
        });
    }
    if dst.direction != PortDirection::Input {
        return Err(RoutingError::PortMismatch {
            reason: format!("destination port `{}` must be an Input port", dst.name),
        });
    }
    let kind = match (src.kind, dst.kind) {
        (PortKind::Audio, PortKind::Audio) => PortKind::Audio,
        (PortKind::Midi, PortKind::Midi) => PortKind::Midi,
        (PortKind::Sidechain, PortKind::Sidechain) => PortKind::Sidechain,
        (PortKind::Audio, PortKind::Sidechain) => PortKind::Sidechain,
        (sk, dk) => {
            return Err(RoutingError::PortMismatch {
                reason: format!("incompatible port kinds: {sk:?} -> {dk:?}"),
            });
        }
    };
    if src.channels != dst.channels {
        return Err(RoutingError::PortMismatch {
            reason: format!(
                "channel count mismatch: src `{}` has {}, dst `{}` has {}",
                src.name, src.channels, dst.name, dst.channels
            ),
        });
    }
    Ok(kind)
}
