//! Bit-level connectivity analysis: pin lookup and validator rules
//! R8, R9, R10 and R13.
//!
//! ## Why bit level?
//!
//! A net is a *bundle* of wires. `sum[3:0]` may be driven by four different
//! cells, one bit each, and that is perfectly legal; judging "is `sum`
//! driven?" on the whole bundle would be wrong. So every rule here works on
//! **net bits**: the pair `(net or port name, bit index)` is one electrical
//! node, and each node gets a small integer id.
//!
//! ```text
//!   drivers (who pushes a value onto the node)      readers (who samples it)
//!   ───────────────────────────────────────         ──────────────────────
//!   output pin of a built-in cell                   input pin of a cell
//!   OUTPUT port of an instantiated user module      INPUT port of an instantiated module
//!   INPUT port of the module being checked          OUTPUT port of the module being checked
//! ```
//!
//! * **R8** — a node has at most one driver (all-`TBUF` buses are exempt).
//! * **R9** — a node read by a cell input pin has a driver.
//! * **R13** — a node that is an OUTPUT port bit has a driver (warning).
//! * **R10** — the graph "input-bit -> output-bit of every combinational
//!   cell" has no cycle.
//!
//! ## Why R10 lets cycles through flip-flops pass
//!
//! A flip-flop's `Q` only changes at a clock edge, and it samples `D` *before*
//! the edge. So `Q -> logic -> D` does not make `Q` depend on itself within
//! one instant; it makes `Q`'s *next* value depend on its *current* one. That
//! is just state, and every counter and FSM is built from it. A loop made of
//! combinational gates only (`Y -> NOT -> A` of the same gate) has no such
//! break: the value would have to equal its own inverse. So when building the
//! graph, `DFF*` and `DLATCH` cells contribute **no** input->output edges
//! (the cycle is "cut" there), and any cycle that remains is a real one.
//!
//! ## Cycles through hierarchy
//!
//! An instance of a user module is not a black box for R10: a module that
//! registers its output must not make its parent look cyclic. For every user
//! module we therefore compute (once) which input-port bits reach which
//! output-port bits combinationally, by flattening that module and
//! searching the flat bit graph, and use those pairs as the instance's edges.

use std::collections::HashMap;

use crate::cells::BUILTIN_CELL_TYPES;
use crate::flatten::flatten_module;
use crate::netlist::{Direction, Module, Netlist, ValidationReport};

/// A pin of a built-in cell or a port of a user module.
#[derive(Debug, Clone)]
pub(crate) struct PinInfo {
    pub name: String,
    pub dir: Direction,
    pub width: u32,
}

/// Pins of `cell_type`: built-in cell first, otherwise a user module's ports.
/// `None` means the type is unknown (rule R2).
pub(crate) fn cell_pins(nl: &Netlist, cell_type: &str) -> Option<Vec<PinInfo>> {
    if let Some(sig) = BUILTIN_CELL_TYPES.get(cell_type) {
        let mk = |n: &&str, dir: Direction| PinInfo {
            name: (*n).to_string(),
            dir,
            width: sig.width(n),
        };
        let mut v: Vec<PinInfo> = sig.inputs.iter().map(|n| mk(n, Direction::Input)).collect();
        v.extend(sig.outputs.iter().map(|n| mk(n, Direction::Output)));
        Some(v)
    } else {
        nl.modules.get(cell_type).map(|m| {
            m.ports
                .iter()
                .map(|p| PinInfo {
                    name: p.name.clone(),
                    dir: p.direction.clone(),
                    width: p.width,
                })
                .collect()
        })
    }
}

/// Flip-flops and latches: their `Q` is a state element, so R10 cuts the
/// path from their inputs to their output.
fn is_sequential(cell_type: &str) -> bool {
    cell_type.starts_with("DFF") || cell_type == "DLATCH"
}

/// Dense numbering of `(net, bit)` pairs for one module. Ports come first,
/// then nets; on a duplicate name the first declaration wins (duplicates are
/// reported separately).
struct BitSpace {
    base: HashMap<String, (usize, u32)>,
    names: Vec<(String, u32)>,
}

impl BitSpace {
    fn new(module: &Module) -> Self {
        let mut base = HashMap::new();
        let mut names = Vec::new();
        let decls = module
            .ports
            .iter()
            .map(|p| (&p.name, p.width))
            .chain(module.nets.iter().map(|n| (&n.name, n.width)));
        for (name, width) in decls {
            if base.contains_key(name) {
                continue;
            }
            base.insert(name.clone(), (names.len(), width));
            for b in 0..width {
                names.push((name.clone(), b));
            }
        }
        Self { base, names }
    }

    fn id(&self, net: &str, bit: u32) -> Option<usize> {
        let &(off, w) = self.base.get(net)?;
        (bit < w).then(|| off + bit as usize)
    }

    fn label(&self, id: usize) -> String {
        let (n, b) = &self.names[id];
        format!("{n}[{b}]")
    }
}

/// Combinational dependency pairs of a user module:
/// `(input port, bit, output port, bit)`.
type Summary = Vec<(String, u32, String, u32)>;

struct Driver {
    label: String,
    tbuf: bool,
}

/// Everything the four rules need, extracted in a single pass.
struct Graph {
    space: BitSpace,
    drivers: Vec<Vec<Driver>>,
    ext_driven: Vec<bool>,
    reads: Vec<(usize, String)>,
    edges: Vec<(usize, usize)>,
}

fn build_graph(module: &Module, nl: &Netlist, summaries: &mut HashMap<String, Summary>) -> Graph {
    let space = BitSpace::new(module);
    let n = space.names.len();
    let mut g = Graph {
        drivers: (0..n).map(|_| Vec::new()).collect(),
        ext_driven: vec![false; n],
        reads: Vec::new(),
        edges: Vec::new(),
        space,
    };

    // The module's own INPUT ports drive their bits from outside.
    for p in &module.ports {
        for b in 0..p.width {
            let Some(id) = g.space.id(&p.name, b) else {
                continue;
            };
            match p.direction {
                Direction::Input => g.drivers[id].push(Driver {
                    label: format!("input port {}", p.name),
                    tbuf: false,
                }),
                Direction::Inout => g.ext_driven[id] = true,
                Direction::Output => {}
            }
        }
    }

    for inst in &module.instances {
        let Some(pins) = cell_pins(nl, &inst.cell_type) else {
            continue;
        };
        // pin name -> node ids, bit i of the pin = ids[i]. Skip bad connections.
        let mut pin_ids: HashMap<&str, Vec<usize>> = HashMap::new();
        for pin in &pins {
            let Some(slice) = inst.connections.get(&pin.name) else {
                continue;
            };
            if slice.width() != pin.width {
                continue;
            }
            let ids: Option<Vec<usize>> = slice
                .bits
                .iter()
                .map(|&b| g.space.id(&slice.net, b))
                .collect();
            if let Some(ids) = ids {
                pin_ids.insert(pin.name.as_str(), ids);
            }
        }

        let tbuf = inst.cell_type == "TBUF";
        for pin in &pins {
            let Some(ids) = pin_ids.get(pin.name.as_str()) else {
                continue;
            };
            for &id in ids {
                match pin.dir {
                    Direction::Input => g
                        .reads
                        .push((id, format!("instance {}.{}", inst.name, pin.name))),
                    Direction::Output => g.drivers[id].push(Driver {
                        label: format!("{}.{}", inst.name, pin.name),
                        tbuf,
                    }),
                    Direction::Inout => g.ext_driven[id] = true,
                }
            }
        }

        // Combinational edges.
        if BUILTIN_CELL_TYPES.contains_key(inst.cell_type.as_str()) {
            if is_sequential(&inst.cell_type) {
                continue;
            }
            let ins: Vec<usize> = pins
                .iter()
                .filter(|p| p.dir == Direction::Input)
                .filter_map(|p| pin_ids.get(p.name.as_str()))
                .flatten()
                .copied()
                .collect();
            let outs: Vec<usize> = pins
                .iter()
                .filter(|p| p.dir == Direction::Output)
                .filter_map(|p| pin_ids.get(p.name.as_str()))
                .flatten()
                .copied()
                .collect();
            for &i in &ins {
                for &o in &outs {
                    g.edges.push((i, o));
                }
            }
        } else {
            let summary = summaries
                .entry(inst.cell_type.clone())
                .or_insert_with(|| module_summary(nl, &inst.cell_type))
                .clone();
            for (ip, ib, op, ob) in &summary {
                let from = pin_ids.get(ip.as_str()).and_then(|v| v.get(*ib as usize));
                let to = pin_ids.get(op.as_str()).and_then(|v| v.get(*ob as usize));
                if let (Some(&f), Some(&t)) = (from, to) {
                    g.edges.push((f, t));
                }
            }
        }
    }
    g
}

/// Which input-port bits of `name` combinationally reach which output-port
/// bits, found by flattening the module and walking its flat bit graph.
/// A module that cannot be flattened contributes no edges (the other rules
/// already report the underlying problem).
fn module_summary(nl: &Netlist, name: &str) -> Summary {
    let Ok(flat) = flatten_module(nl, name) else {
        return Vec::new();
    };
    let Some(module) = flat.modules.get(name) else {
        return Vec::new();
    };
    let g = build_graph(module, &flat, &mut HashMap::new());
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); g.space.names.len()];
    for &(f, t) in &g.edges {
        adj[f].push(t);
    }
    let mut out = Vec::new();
    for p in module
        .ports
        .iter()
        .filter(|p| p.direction == Direction::Input)
    {
        for b in 0..p.width {
            let Some(start) = g.space.id(&p.name, b) else {
                continue;
            };
            // Iterative DFS.
            let mut seen = vec![false; adj.len()];
            let mut stack = vec![start];
            seen[start] = true;
            while let Some(cur) = stack.pop() {
                for &nx in &adj[cur] {
                    if !seen[nx] {
                        seen[nx] = true;
                        stack.push(nx);
                    }
                }
            }
            for q in module
                .ports
                .iter()
                .filter(|q| q.direction == Direction::Output)
            {
                for ob in 0..q.width {
                    if let Some(id) = g.space.id(&q.name, ob) {
                        if seen[id] {
                            out.push((p.name.clone(), b, q.name.clone(), ob));
                        }
                    }
                }
            }
        }
    }
    out
}

/// Run R8, R9, R13 and R10 on one module.
pub(crate) fn check_connectivity(
    mod_name: &str,
    module: &Module,
    nl: &Netlist,
    summaries: &mut HashMap<String, Summary>,
    report: &mut ValidationReport,
) {
    let g = build_graph(module, nl, summaries);

    // R8 — at most one driver per bit (a bus of only TBUFs may share a bit).
    for (id, ds) in g.drivers.iter().enumerate() {
        if ds.len() > 1 && !ds.iter().all(|d| d.tbuf) {
            let who: Vec<&str> = ds.iter().map(|d| d.label.as_str()).collect();
            report.errors.push(format!(
                "R8: module {mod_name:?}: {} has {} drivers ({})",
                g.space.label(id),
                ds.len(),
                who.join(", ")
            ));
        }
    }

    // R9 — every bit read by a cell input pin has a driver.
    for (id, who) in &g.reads {
        if g.drivers[*id].is_empty() && !g.ext_driven[*id] {
            report.errors.push(format!(
                "R9: module {mod_name:?}: {who} reads undriven net bit {}",
                g.space.label(*id)
            ));
        }
    }

    // R13 — every OUTPUT port bit has a driver (warning).
    for p in module
        .ports
        .iter()
        .filter(|p| p.direction == Direction::Output)
    {
        for b in 0..p.width {
            if let Some(id) = g.space.id(&p.name, b) {
                if g.drivers[id].is_empty() && !g.ext_driven[id] {
                    report.warnings.push(format!(
                        "R13: module {mod_name:?}: output port bit {} is not driven",
                        g.space.label(id)
                    ));
                }
            }
        }
    }

    // R10 — combinational cycles.
    if let Some(cycle) = find_cycle(g.space.names.len(), &g.edges) {
        let path: Vec<String> = cycle.iter().map(|&i| g.space.label(i)).collect();
        report.errors.push(format!(
            "R10: module {mod_name:?}: combinational cycle {}",
            path.join(" -> ")
        ));
    }
}

/// Find one cycle in the directed graph with `n` nodes, or `None`.
///
/// Kahn's algorithm peels off nodes with no incoming edges until none are
/// left; anything that survives is on a cycle or downstream of one. Every
/// survivor has a surviving predecessor, so walking predecessors from the
/// smallest survivor must eventually repeat a node, and the repeated stretch
/// is a genuine cycle. Everything is iterative, so graph size cannot
/// overflow the stack, and the smallest-id choices make the answer
/// deterministic. The returned path starts and ends at the same node.
fn find_cycle(n: usize, edges: &[(usize, usize)]) -> Option<Vec<usize>> {
    let mut indeg = vec![0usize; n];
    let mut succ: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut pred: Vec<Vec<usize>> = vec![Vec::new(); n];
    for &(f, t) in edges {
        indeg[t] += 1;
        succ[f].push(t);
        pred[t].push(f);
    }
    let mut queue: Vec<usize> = (0..n).filter(|&i| indeg[i] == 0).collect();
    let mut removed = vec![false; n];
    while let Some(x) = queue.pop() {
        removed[x] = true;
        for &y in &succ[x] {
            indeg[y] -= 1;
            if indeg[y] == 0 {
                queue.push(y);
            }
        }
    }
    let start = (0..n).find(|&i| !removed[i])?;
    let mut pos: HashMap<usize, usize> = HashMap::new();
    let mut walk: Vec<usize> = Vec::new();
    let mut cur = start;
    loop {
        if let Some(&p) = pos.get(&cur) {
            let mut cyc: Vec<usize> = walk[p..].to_vec();
            cyc.reverse(); // we walked against the edges
            cyc.push(cyc[0]);
            return Some(cyc);
        }
        pos.insert(cur, walk.len());
        walk.push(cur);
        cur = *pred[cur]
            .iter()
            .filter(|&&p| !removed[p])
            .min()
            .expect("survivor has survivor pred");
    }
}
