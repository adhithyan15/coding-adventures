//! Acyclic modulation routing matrix with iterative Kahn cycle detection (`DAW01`).
//!
//! Enforces `MAX_MOD_NODES = 128`, `MAX_MOD_ROUTES = 128`, finite depth/polarity
//! clamping, and iterative topological ordering rejecting feedback cycles
//! fail-closed (**CWE-400 / CWE-674 / CWE-835**).

use std::collections::VecDeque;

use crate::error::{
    flush_denormal_unchecked, validate_finite, EnvelopeLfoError, MAX_MOD_NODES, MAX_MOD_ROUTES,
};

/// A directed modulation route from `source` node to `target` node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModRoute {
    pub source: u16,
    pub target: u16,
    /// Modulation depth, validated finite and clamped to `[-1.0, 1.0]`.
    pub depth: f64,
    /// When `true`, source contributes over `[-1.0, 1.0]`; when `false`, over `[0.0, 1.0]`.
    pub bipolar: bool,
}

/// Directed acyclic modulation matrix evaluated iteratively in topological order.
#[derive(Debug, Clone)]
pub struct ModulationMatrix {
    node_count: usize,
    routes: Vec<ModRoute>,
    topo_order: Vec<u16>,
    outgoing: Vec<Vec<usize>>,
}

impl ModulationMatrix {
    /// Construct an empty modulation matrix with `node_count` slots (`1..=MAX_MOD_NODES`).
    pub fn new(node_count: usize) -> Result<Self, EnvelopeLfoError> {
        if node_count == 0 {
            return Err(EnvelopeLfoError::OutOfRange {
                field: "node_count",
                detail: "node_count must be >= 1".to_string(),
            });
        }
        if node_count > MAX_MOD_NODES {
            return Err(EnvelopeLfoError::LimitExceeded {
                limit: "MAX_MOD_NODES",
                actual: node_count,
                max: MAX_MOD_NODES,
            });
        }
        let topo_order = (0..node_count).map(|i| i as u16).collect();
        let outgoing = vec![Vec::new(); node_count];
        Ok(Self {
            node_count,
            routes: Vec::new(),
            topo_order,
            outgoing,
        })
    }

    /// Number of modulation nodes in this matrix.
    #[inline]
    pub fn node_count(&self) -> usize {
        self.node_count
    }

    /// Currently registered modulation routes.
    #[inline]
    pub fn routes(&self) -> &[ModRoute] {
        &self.routes
    }

    /// Cached topological evaluation order.
    #[inline]
    pub fn topological_order(&self) -> &[u16] {
        &self.topo_order
    }

    /// Remove all routes and reset topological order to `0..node_count`.
    pub fn clear(&mut self) {
        self.routes.clear();
        for list in &mut self.outgoing {
            list.clear();
        }
        self.topo_order = (0..self.node_count).map(|i| i as u16).collect();
    }

    /// Add a modulation route after verifying bounds, finiteness, and acyclicity.
    ///
    /// Runs iterative Kahn's topological sort over the candidate graph before
    /// committing; if a cycle is detected, state is left unchanged and
    /// `Err(EnvelopeLfoError::CycleDetected { .. })` is returned.
    pub fn add_route(&mut self, route: ModRoute) -> Result<(), EnvelopeLfoError> {
        if self.routes.len() >= MAX_MOD_ROUTES {
            return Err(EnvelopeLfoError::LimitExceeded {
                limit: "MAX_MOD_ROUTES",
                actual: self.routes.len() + 1,
                max: MAX_MOD_ROUTES,
            });
        }
        let src = route.source as usize;
        let dst = route.target as usize;
        if src >= self.node_count {
            return Err(EnvelopeLfoError::OutOfRange {
                field: "source",
                detail: format!("node {src} >= node_count {}", self.node_count),
            });
        }
        if dst >= self.node_count {
            return Err(EnvelopeLfoError::OutOfRange {
                field: "target",
                detail: format!("node {dst} >= node_count {}", self.node_count),
            });
        }
        let depth = validate_finite("depth", route.depth)?;
        let clamped_depth = flush_denormal_unchecked(depth.clamp(-1.0, 1.0));
        if src == dst {
            return Err(EnvelopeLfoError::CycleDetected {
                source: route.source,
                target: route.target,
            });
        }

        let clean_route = ModRoute {
            source: route.source,
            target: route.target,
            depth: clamped_depth,
            bipolar: route.bipolar,
        };

        let mut candidate_routes = self.routes.clone();
        candidate_routes.push(clean_route);
        let (order, outgoing) = Self::kahn_toposort(self.node_count, &candidate_routes)
            .ok_or(EnvelopeLfoError::CycleDetected {
                source: route.source,
                target: route.target,
            })?;

        self.routes = candidate_routes;
        self.topo_order = order;
        self.outgoing = outgoing;
        Ok(())
    }

    /// Iterative Kahn's algorithm returning `(topo_order, outgoing_route_indices)`,
    /// or `None` if a directed cycle exists (**CWE-674 / CWE-835**).
    fn kahn_toposort(
        node_count: usize,
        routes: &[ModRoute],
    ) -> Option<(Vec<u16>, Vec<Vec<usize>>)> {
        let mut in_degree = vec![0usize; node_count];
        let mut outgoing = vec![Vec::new(); node_count];
        for (idx, r) in routes.iter().enumerate() {
            let s = r.source as usize;
            let t = r.target as usize;
            outgoing[s].push(idx);
            in_degree[t] += 1;
        }

        let mut queue = VecDeque::with_capacity(node_count);
        for (node, &deg) in in_degree.iter().enumerate() {
            if deg == 0 {
                queue.push_back(node as u16);
            }
        }

        let mut order = Vec::with_capacity(node_count);
        while let Some(u) = queue.pop_front() {
            order.push(u);
            for &route_idx in &outgoing[u as usize] {
                let v = routes[route_idx].target as usize;
                in_degree[v] -= 1;
                if in_degree[v] == 0 {
                    queue.push_back(v as u16);
                }
            }
        }

        if order.len() == node_count {
            Some((order, outgoing))
        } else {
            None
        }
    }

    /// Evaluate the acyclic modulation graph iteratively in topological order.
    ///
    /// - Validates every element of `base_values` is finite (**CWE-20**).
    /// - Propagates `depth`-weighted contributions along topological order,
    ///   clamping unipolar sources to `[0.0, 1.0]` and bipolar values to `[-1.0, 1.0]`.
    /// - Flushes subnormals and `-0.0` to `+0.0`.
    pub fn evaluate(
        &self,
        base_values: &[f64],
        out_values: &mut [f64],
    ) -> Result<(), EnvelopeLfoError> {
        if base_values.len() != self.node_count {
            return Err(EnvelopeLfoError::OutOfRange {
                field: "base_values",
                detail: format!(
                    "expected {} entries, got {}",
                    self.node_count,
                    base_values.len()
                ),
            });
        }
        if out_values.len() != self.node_count {
            return Err(EnvelopeLfoError::OutOfRange {
                field: "out_values",
                detail: format!(
                    "expected {} entries, got {}",
                    self.node_count,
                    out_values.len()
                ),
            });
        }

        for &val in base_values {
            let _ = validate_finite("base_values", val)?;
        }
        for (i, &val) in base_values.iter().enumerate() {
            out_values[i] = flush_denormal_unchecked(val.clamp(-1.0, 1.0));
        }

        for &u in &self.topo_order {
            let src_idx = u as usize;
            let clamped_node = flush_denormal_unchecked(out_values[src_idx].clamp(-1.0, 1.0));
            out_values[src_idx] = clamped_node;

            for &route_idx in &self.outgoing[src_idx] {
                let route = &self.routes[route_idx];
                let eff_src = if route.bipolar {
                    clamped_node
                } else {
                    clamped_node.clamp(0.0, 1.0)
                };
                let dst_idx = route.target as usize;
                let updated = out_values[dst_idx] + eff_src * route.depth;
                if !updated.is_finite() {
                    return Err(EnvelopeLfoError::NonFiniteOutput);
                }
                out_values[dst_idx] = flush_denormal_unchecked(updated.clamp(-1.0, 1.0));
            }
        }

        Ok(())
    }
}
