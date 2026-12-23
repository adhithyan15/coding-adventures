//! Exact-domain integer validation and boundary operations matching
//! `code/specs/audio-routing-graph.warrant` (`AUD08` / `VER04h`).
//!
//! All 7 functions operate purely in checked `u64` arithmetic with zero
//! allocation, zero floating-point math, and zero panics.

use crate::error::{
    RoutingError, MAX_AUTOMATION_POINTS, MAX_EDGES, MAX_LATENCY_SAMPLES, MAX_NODES,
    MAX_WORK_BUDGET,
};

/// Validated total node count returned by [`validate_node_budget_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeCount {
    /// Resulting active node count (`<= MAX_NODES`).
    pub nodes: u64,
}

/// Validated total edge count returned by [`validate_edge_budget_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeCount {
    /// Resulting active edge count (`<= MAX_EDGES`).
    pub edges: u64,
}

/// Result of one Kahn topological sort relaxation step returned by [`validate_topo_step_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TopoStep {
    /// Remaining incoming edges on the target node after decrementing by `1`.
    pub next_indegree: u64,
    /// Next topological rank after popping the current zero-indegree node.
    pub next_rank: u64,
}

/// Validated latency sample count returned by [`advance_pdc_latency_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LatencySamples {
    /// Cumulative path latency in samples (`<= MAX_LATENCY_SAMPLES`).
    pub samples: u64,
}

/// Per-branch PDC alignment result returned by [`compute_branch_delay_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BranchCompensation {
    /// Arrival latency of the source branch at the target input (`src_arrival + src_latency`).
    pub edge_arrival: u64,
    /// Delay-line samples required to align this branch with `target_arrival`.
    pub branch_delay: u64,
}

/// Validated automation segment span returned by [`validate_automation_segment_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutomationSpan {
    /// Positive segment sample span (`end_sample - start_sample >= 1`).
    pub segment_len: u64,
    /// Sample offset within the segment (`eval_sample - start_sample`).
    pub offset: u64,
}

/// Remaining work units returned by [`validate_work_budget_u64`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetRemaining {
    /// Uncharged work units remaining after deducting `requested`.
    pub remaining: u64,
}

/// Validate that adding `delta_nodes` to `current_nodes` does not overflow
/// `u64` or exceed `MAX_NODES` (`512`).
pub fn validate_node_budget_u64(
    current_nodes: u64,
    delta_nodes: u64,
) -> Result<NodeCount, RoutingError> {
    let total = current_nodes
        .checked_add(delta_nodes)
        .ok_or(RoutingError::ArithmeticOverflow {
            context: "node budget",
        })?;
    if total > MAX_NODES as u64 {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_NODES",
            actual: total,
            max: MAX_NODES as u64,
        });
    }
    Ok(NodeCount { nodes: total })
}

/// Validate that adding `delta_edges` to `current_edges` does not overflow
/// `u64` or exceed `MAX_EDGES` (`4096`).
pub fn validate_edge_budget_u64(
    current_edges: u64,
    delta_edges: u64,
) -> Result<EdgeCount, RoutingError> {
    let total = current_edges
        .checked_add(delta_edges)
        .ok_or(RoutingError::ArithmeticOverflow {
            context: "edge budget",
        })?;
    if total > MAX_EDGES as u64 {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_EDGES",
            actual: total,
            max: MAX_EDGES as u64,
        });
    }
    Ok(EdgeCount { edges: total })
}

/// Validate one iterative Kahn topological sort step:
/// - `node_count` must lie in `1..=MAX_NODES`,
/// - `remaining_indegree` must be `>= 1` before decrementing,
/// - `popped_rank` must be `< node_count`.
pub fn validate_topo_step_u64(
    remaining_indegree: u64,
    popped_rank: u64,
    node_count: u64,
) -> Result<TopoStep, RoutingError> {
    if node_count == 0 {
        return Err(RoutingError::InvalidParameter {
            field: "node_count",
            reason: "node_count must be >= 1".to_string(),
        });
    }
    if node_count > MAX_NODES as u64 {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_NODES",
            actual: node_count,
            max: MAX_NODES as u64,
        });
    }
    if remaining_indegree == 0 {
        return Err(RoutingError::InvalidParameter {
            field: "remaining_indegree",
            reason: "cannot decrement zero indegree".to_string(),
        });
    }
    if popped_rank >= node_count {
        return Err(RoutingError::OutOfBounds {
            context: "topological rank exceeds node_count",
        });
    }
    Ok(TopoStep {
        next_indegree: remaining_indegree - 1,
        next_rank: popped_rank + 1,
    })
}

/// Compute `src_arrival + src_latency` in checked `u64` arithmetic, enforcing
/// [`MAX_LATENCY_SAMPLES`] (`1_048_576`) on both operands and their sum.
pub fn advance_pdc_latency_u64(
    src_arrival: u64,
    src_latency: u64,
) -> Result<LatencySamples, RoutingError> {
    if src_arrival > MAX_LATENCY_SAMPLES {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_LATENCY_SAMPLES",
            actual: src_arrival,
            max: MAX_LATENCY_SAMPLES,
        });
    }
    if src_latency > MAX_LATENCY_SAMPLES {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_LATENCY_SAMPLES",
            actual: src_latency,
            max: MAX_LATENCY_SAMPLES,
        });
    }
    let sum = src_arrival
        .checked_add(src_latency)
        .ok_or(RoutingError::ArithmeticOverflow {
            context: "pdc latency sum",
        })?;
    if sum > MAX_LATENCY_SAMPLES {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_LATENCY_SAMPLES",
            actual: sum,
            max: MAX_LATENCY_SAMPLES,
        });
    }
    Ok(LatencySamples { samples: sum })
}

/// Compute `edge_arrival = src_arrival + src_latency` and
/// `branch_delay = target_arrival - edge_arrival` for automatic PDC branch alignment.
pub fn compute_branch_delay_u64(
    target_arrival: u64,
    src_arrival: u64,
    src_latency: u64,
) -> Result<BranchCompensation, RoutingError> {
    if target_arrival > MAX_LATENCY_SAMPLES {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_LATENCY_SAMPLES",
            actual: target_arrival,
            max: MAX_LATENCY_SAMPLES,
        });
    }
    let edge_arrival = advance_pdc_latency_u64(src_arrival, src_latency)?.samples;
    if edge_arrival > target_arrival {
        return Err(RoutingError::OutOfBounds {
            context: "edge_arrival exceeds target_arrival",
        });
    }
    Ok(BranchCompensation {
        edge_arrival,
        branch_delay: target_arrival - edge_arrival,
    })
}

/// Validate automation lane point budget (`1..=MAX_AUTOMATION_POINTS`) and
/// sample segment `[start_sample, end_sample]` containing `eval_sample`.
pub fn validate_automation_segment_u64(
    start_sample: u64,
    end_sample: u64,
    eval_sample: u64,
    point_count: u64,
) -> Result<AutomationSpan, RoutingError> {
    if point_count == 0 {
        return Err(RoutingError::InvalidParameter {
            field: "point_count",
            reason: "point_count must be >= 1".to_string(),
        });
    }
    if point_count > MAX_AUTOMATION_POINTS as u64 {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_AUTOMATION_POINTS",
            actual: point_count,
            max: MAX_AUTOMATION_POINTS as u64,
        });
    }
    if start_sample > end_sample {
        return Err(RoutingError::InvalidParameter {
            field: "start_sample",
            reason: "start_sample exceeds end_sample".to_string(),
        });
    }
    if start_sample == end_sample {
        return Err(RoutingError::ZeroDivision {
            field: "segment_len",
        });
    }
    if eval_sample < start_sample || eval_sample > end_sample {
        return Err(RoutingError::OutOfBounds {
            context: "eval_sample outside automation segment",
        });
    }
    Ok(AutomationSpan {
        segment_len: end_sample - start_sample,
        offset: eval_sample - start_sample,
    })
}

/// Validate and deduct `requested` work units from `remaining <= MAX_WORK_BUDGET`.
pub fn validate_work_budget_u64(
    remaining: u64,
    requested: u64,
) -> Result<BudgetRemaining, RoutingError> {
    if remaining > MAX_WORK_BUDGET {
        return Err(RoutingError::LimitExceeded {
            limit: "MAX_WORK_BUDGET",
            actual: remaining,
            max: MAX_WORK_BUDGET,
        });
    }
    if requested > remaining {
        return Err(RoutingError::WorkBudgetExhausted {
            requested,
            remaining,
        });
    }
    Ok(BudgetRemaining {
        remaining: remaining - requested,
    })
}
