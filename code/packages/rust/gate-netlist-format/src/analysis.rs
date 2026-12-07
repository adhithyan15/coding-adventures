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
//! registers its output must not make its parent look cyclic. Modules are
//! therefore analysed **children first** (an iterative post-order walk of the
//! instance graph, so deep hierarchies cannot overflow the stack and
//! recursive ones simply terminate). Each module's bit graph yields a
//! *summary*: which input-port bits combinationally reach which output-port
//! bits. A parent uses those pairs as the edges of the instance.
//!
//! ## Resource bounds
//!
//! The netlist may be hostile (see the limits in `netlist.rs`), so beyond the
//! width caps the analysis itself is bounded: per module at most
//! [`MAX_EDGES`] graph edges, and at most [`MAX_SUMMARY_PAIRS`] summary pairs /
//! [`MAX_SUMMARY_STEPS`] search steps per summary. When a bound is hit the
//! affected R10 check is skipped and a *warning* says so; it is never silently
//! dropped and never allocates without limit.

use std::collections::HashMap;

use crate::cells::BUILTIN_CELL_TYPES;
use crate::netlist::{Direction, Instance, Module, Netlist, ValidationReport};

/// Most dependency edges one module's bit graph may hold.
const MAX_EDGES: usize = 10_000_000;
/// Most (input bit, output bit) pairs in one module summary.
const MAX_SUMMARY_PAIRS: usize = 2_000_000;
/// Most search steps spent building one module summary.
const MAX_SUMMARY_STEPS: u64 = 100_000_000;
/// Whole-design caps: the per-module bounds above are not cumulative, so a
/// design of many modules could still add up to unbounded work. Once one of
/// these runs out, remaining modules skip R10 (with a warning).
const MAX_TOTAL_EDGES: u64 = 50_000_000;
const MAX_TOTAL_PAIRS: u64 = 4_000_000;
const MAX_TOTAL_STEPS: u64 = 200_000_000;
/// Most diagnostics of one rule reported per module.
const MAX_REPORTED: usize = 100;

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
/// reported separately). Memory is one `HashMap` entry per *net*, not per bit.
struct BitSpace {
    base: HashMap<String, (usize, u32)>,
    /// `(first node id, name)` per net, ascending, for turning ids back into labels.
    starts: Vec<(usize, String)>,
    total: usize,
}

impl BitSpace {
    fn new(module: &Module) -> Self {
        let mut base = HashMap::new();
        let mut starts = Vec::new();
        let mut total = 0usize;
        let decls = module
            .ports
            .iter()
            .map(|p| (&p.name, p.width))
            .chain(module.nets.iter().map(|n| (&n.name, n.width)));
        for (name, width) in decls {
            if base.contains_key(name) {
                continue;
            }
            base.insert(name.clone(), (total, width));
            starts.push((total, name.clone()));
            total += width as usize;
        }
        Self {
            base,
            starts,
            total,
        }
    }

    fn id(&self, net: &str, bit: u32) -> Option<u32> {
        let &(off, w) = self.base.get(net)?;
        (bit < w).then(|| (off + bit as usize) as u32)
    }

    fn label(&self, id: u32) -> String {
        let id = id as usize;
        let k = self.starts.partition_point(|(o, _)| *o <= id) - 1;
        let (off, name) = &self.starts[k];
        format!("{name}[{}]", id - off)
    }
}

/// Compressed adjacency lists: targets of node `i` are
/// `to[start[i]..start[i + 1]]`.
struct Csr {
    start: Vec<u32>,
    to: Vec<u32>,
}

impl Csr {
    fn new(n: usize, edges: impl Iterator<Item = (u32, u32)> + Clone) -> Self {
        let mut start = vec![0u32; n + 1];
        for (f, _) in edges.clone() {
            start[f as usize + 1] += 1;
        }
        for i in 0..n {
            start[i + 1] += start[i];
        }
        let mut fill = start.clone();
        let mut to = vec![0u32; start[n] as usize];
        for (f, t) in edges {
            to[fill[f as usize] as usize] = t;
            fill[f as usize] += 1;
        }
        Self { start, to }
    }

    fn of(&self, i: usize) -> &[u32] {
        &self.to[self.start[i] as usize..self.start[i + 1] as usize]
    }
}

/// Combinational dependency pairs of a user module:
/// `(input port index, bit, output port index, bit)`; port indices refer to
/// the module's `ports` vector.
struct Summary {
    pairs: Vec<(u32, u32, u32, u32)>,
    /// Output-port bits `(port index, bit)` that nothing inside the module
    /// drives (the R13 warning). An instance of the module does not really
    /// drive these bits, so its parent must not count them as driven:
    /// otherwise "valid" would not survive flattening, where the bit becomes
    /// a plain undriven net (R9).
    undriven: std::collections::HashSet<(u32, u32)>,
}

type Summaries = HashMap<String, Option<Summary>>;

/// What is left of the whole-design analysis budget.
struct Budget {
    edges: u64,
    pairs: u64,
    steps: u64,
}

/// Everything the four rules need, extracted in a single pass.
struct Graph {
    space: BitSpace,
    /// Number of drivers per node, saturating at 255.
    ndrivers: Vec<u8>,
    /// Does the node have a driver that is not a `TBUF`?
    non_tbuf: Vec<bool>,
    ext_driven: Vec<bool>,
    edges: Vec<(u32, u32)>,
    edges_truncated: bool,
}

/// Instance pins that are validly connected, each with its node ids
/// (`ids[i]` is pin bit `i`). Pins with broken connections (reported by
/// R4-R7) are skipped.
fn resolve_pins(space: &BitSpace, inst: &Instance, nl: &Netlist) -> Vec<(PinInfo, Vec<u32>)> {
    let Some(pins) = cell_pins(nl, &inst.cell_type) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for pin in pins {
        let Some(slice) = inst.connections.get(&pin.name) else {
            continue;
        };
        if slice.width() != pin.width {
            continue;
        }
        let ids: Option<Vec<u32>> = slice
            .bits
            .iter()
            .map(|&b| space.id(&slice.net, b))
            .collect();
        if let Some(ids) = ids {
            out.push((pin, ids));
        }
    }
    out
}

fn build_graph(module: &Module, nl: &Netlist, summaries: &Summaries, budget: &mut Budget) -> Graph {
    let space = BitSpace::new(module);
    let n = space.total;
    let mut g = Graph {
        ndrivers: vec![0; n],
        non_tbuf: vec![false; n],
        ext_driven: vec![false; n],
        edges: Vec::new(),
        edges_truncated: false,
        space,
    };

    // The module's own INPUT ports drive their bits from outside.
    for p in &module.ports {
        for b in 0..p.width {
            let Some(id) = g.space.id(&p.name, b) else {
                continue;
            };
            let id = id as usize;
            match p.direction {
                Direction::Input => {
                    g.ndrivers[id] = g.ndrivers[id].saturating_add(1);
                    g.non_tbuf[id] = true;
                }
                Direction::Inout => g.ext_driven[id] = true,
                Direction::Output => {}
            }
        }
    }

    for inst in &module.instances {
        let pins = resolve_pins(&g.space, inst, nl);
        let tbuf = inst.cell_type == "TBUF";
        let undriven = match summaries.get(&inst.cell_type) {
            Some(Some(sm)) => Some((&sm.undriven, nl.modules.get(&inst.cell_type))),
            _ => None,
        };
        for (pin, ids) in &pins {
            let port_idx = undriven
                .and_then(|(_, c)| c.and_then(|c| c.ports.iter().position(|p| p.name == pin.name)));
            for (bit, &id) in ids.iter().enumerate() {
                let id = id as usize;
                if let (Some((und, _)), Some(pi)) = (undriven, port_idx) {
                    if pin.dir == Direction::Output && und.contains(&(pi as u32, bit as u32)) {
                        continue; // not actually driven inside the child
                    }
                }
                match pin.dir {
                    Direction::Output => {
                        g.ndrivers[id] = g.ndrivers[id].saturating_add(1);
                        g.non_tbuf[id] |= !tbuf;
                    }
                    Direction::Inout => g.ext_driven[id] = true,
                    Direction::Input => {}
                }
            }
        }

        // Combinational edges.
        let mut new_edges: Vec<(u32, u32)> = Vec::new();
        if BUILTIN_CELL_TYPES.contains_key(inst.cell_type.as_str()) {
            if is_sequential(&inst.cell_type) {
                continue;
            }
            for (_, ii) in pins.iter().filter(|(p, _)| p.dir == Direction::Input) {
                for (_, oi) in pins.iter().filter(|(p, _)| p.dir == Direction::Output) {
                    for &i in ii {
                        for &o in oi {
                            new_edges.push((i, o));
                        }
                    }
                }
            }
        } else if let (Some(Some(summary)), Some(child)) = (
            summaries.get(&inst.cell_type),
            nl.modules.get(&inst.cell_type),
        ) {
            let by_name: HashMap<&str, &Vec<u32>> =
                pins.iter().map(|(p, ids)| (p.name.as_str(), ids)).collect();
            let port_name = |k: u32| child.ports[k as usize].name.as_str();
            for &(ip, ib, op, ob) in &summary.pairs {
                let from = by_name.get(port_name(ip)).and_then(|v| v.get(ib as usize));
                let to = by_name.get(port_name(op)).and_then(|v| v.get(ob as usize));
                if let (Some(&f), Some(&t)) = (from, to) {
                    new_edges.push((f, t));
                }
            }
        }
        if g.edges.len() + new_edges.len() > MAX_EDGES || new_edges.len() as u64 > budget.edges {
            g.edges_truncated = true;
            break;
        }
        budget.edges -= new_edges.len() as u64;
        g.edges.extend(new_edges);
    }
    g
}

/// Which input-port bits of `module` combinationally reach which output-port
/// bits, by searching its bit graph. `None` when a bound is exceeded.
fn summarize(module: &Module, g: &Graph, budget: &mut Budget) -> Option<Summary> {
    if g.edges_truncated {
        return None;
    }
    let mut undriven = std::collections::HashSet::new();
    for (qi, q) in module.ports.iter().enumerate() {
        if q.direction != Direction::Output {
            continue;
        }
        for ob in 0..q.width {
            if let Some(id) = g.space.id(&q.name, ob) {
                let i = id as usize;
                if g.ndrivers[i] == 0 && !g.ext_driven[i] {
                    undriven.insert((qi as u32, ob));
                }
            }
        }
    }
    if undriven.len() > MAX_SUMMARY_PAIRS.min(budget.pairs as usize) {
        budget.pairs = 0;
        return None;
    }
    budget.pairs -= undriven.len() as u64;
    let n = g.space.total;
    let succ = Csr::new(n, g.edges.iter().copied());
    // `stamp[v] == k` means "reached from the k-th searched input bit";
    // reusing one array avoids an O(n) allocation per input bit.
    let mut stamp = vec![0u32; n];
    let mut round = 0u32;
    let mut steps = 0u64;
    let mut pairs = Vec::new();
    let mut stack: Vec<u32> = Vec::new();
    for (pi, p) in module.ports.iter().enumerate() {
        if p.direction != Direction::Input {
            continue;
        }
        for b in 0..p.width {
            let Some(start) = g.space.id(&p.name, b) else {
                continue;
            };
            if succ.of(start as usize).is_empty() {
                continue;
            }
            round += 1;
            stamp[start as usize] = round;
            stack.push(start);
            while let Some(cur) = stack.pop() {
                for &nx in succ.of(cur as usize) {
                    steps += 1;
                    if stamp[nx as usize] != round {
                        stamp[nx as usize] = round;
                        stack.push(nx);
                    }
                }
            }
            for (qi, q) in module.ports.iter().enumerate() {
                if q.direction != Direction::Output {
                    continue;
                }
                steps += u64::from(q.width);
                for ob in 0..q.width {
                    if let Some(id) = g.space.id(&q.name, ob) {
                        if stamp[id as usize] == round {
                            pairs.push((pi as u32, b, qi as u32, ob));
                        }
                    }
                }
            }
            if steps > MAX_SUMMARY_STEPS.min(budget.steps)
                || pairs.len() > MAX_SUMMARY_PAIRS.min(budget.pairs as usize)
            {
                budget.steps = 0;
                budget.pairs = 0;
                return None;
            }
        }
    }
    budget.steps -= steps;
    budget.pairs -= pairs.len() as u64;
    Some(Summary { pairs, undriven })
}

/// Modules in an order where every module follows the modules it
/// instantiates (iterative DFS post-order; cycles are cut, R11 reports them).
fn post_order<'a>(nl: &'a Netlist, roots: &[&'a String]) -> Vec<&'a str> {
    use std::collections::HashSet;
    let children = |m: &'a str| child_modules(nl, m);
    let mut seen: HashSet<&str> = HashSet::new();
    let mut order = Vec::new();
    for root in roots {
        if !seen.insert(root.as_str()) {
            continue;
        }
        let mut stack: Vec<(&str, Vec<&str>, usize)> =
            vec![(root.as_str(), children(root.as_str()), 0)];
        while let Some((name, kids, idx)) = stack.last_mut() {
            if *idx < kids.len() {
                let kid = kids[*idx];
                *idx += 1;
                if seen.insert(kid) {
                    stack.push((kid, children(kid), 0));
                }
            } else {
                order.push(*name);
                stack.pop();
            }
        }
    }
    order
}

/// Run R8, R9, R13 and R10 on every module (diagnostics in `names` order).
pub(crate) fn check_connectivity(nl: &Netlist, names: &[&String], report: &mut ValidationReport) {
    let mut summaries: Summaries = HashMap::new();
    let mut results: HashMap<&str, ValidationReport> = HashMap::new();
    let mut budget = Budget {
        edges: MAX_TOTAL_EDGES,
        pairs: MAX_TOTAL_PAIRS,
        steps: MAX_TOTAL_STEPS,
    };
    // How many distinct modules instantiate each module: a summary is only
    // needed until its last parent has been analysed, then it is dropped so
    // retained memory does not accumulate over the whole design.
    let mut parents_left: HashMap<&str, usize> = HashMap::new();
    for name in names {
        for child in child_modules(nl, name) {
            *parents_left.entry(child).or_insert(0) += 1;
        }
    }
    for name in post_order(nl, names) {
        let module = &nl.modules[name];
        let g = build_graph(module, nl, &summaries, &mut budget);
        let mut r = ValidationReport::default();
        check_module(name, module, nl, &g, &summaries, &mut r);
        for child in child_modules(nl, name) {
            // every child was counted above, so the entry exists
            let n = parents_left.entry(child).or_insert(1);
            *n = n.saturating_sub(1);
            if *n == 0 {
                summaries.remove(child);
            }
        }
        if parents_left.get(name).copied().unwrap_or(0) > 0 {
            summaries.insert(name.to_string(), summarize(module, &g, &mut budget));
        }
        results.insert(name, r);
    }
    for name in names {
        // every module was analysed above, so a result exists for each name
        let r = results.remove(name.as_str()).unwrap_or_default();
        report.errors.extend(r.errors);
        report.warnings.extend(r.warnings);
    }
}

/// Distinct user modules instantiated directly by module `m`, sorted.
fn child_modules<'a>(nl: &'a Netlist, m: &str) -> Vec<&'a str> {
    let mut v: Vec<&str> = nl.modules[m]
        .instances
        .iter()
        .filter(|i| nl.modules.contains_key(&i.cell_type))
        .map(|i| i.cell_type.as_str())
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

fn check_module(
    mod_name: &str,
    module: &Module,
    nl: &Netlist,
    g: &Graph,
    summaries: &Summaries,
    report: &mut ValidationReport,
) {
    // R8 — at most one driver per bit (a bus of only TBUFs may share a bit).
    let bad: Vec<usize> = (0..g.space.total)
        .filter(|&i| g.ndrivers[i] > 1 && g.non_tbuf[i])
        .take(MAX_REPORTED + 1)
        .collect();
    for &id in bad.iter().take(MAX_REPORTED) {
        let who = drivers_of(g, module, nl, id as u32);
        report.errors.push(format!(
            "R8: module {mod_name:?}: {} has {} drivers ({})",
            g.space.label(id as u32),
            who.len(),
            who.join(", ")
        ));
    }
    if bad.len() > MAX_REPORTED {
        report.errors.push(format!(
            "R8: module {mod_name:?}: further violations suppressed"
        ));
    }

    // R9 — every bit read by a cell input pin has a driver.
    let mut r9 = 0usize;
    'r9: for inst in &module.instances {
        for (pin, ids) in resolve_pins(&g.space, inst, nl) {
            if pin.dir != Direction::Input {
                continue;
            }
            for id in ids {
                let i = id as usize;
                if g.ndrivers[i] == 0 && !g.ext_driven[i] {
                    r9 += 1;
                    if r9 > MAX_REPORTED {
                        report.errors.push(format!(
                            "R9: module {mod_name:?}: further violations suppressed"
                        ));
                        break 'r9;
                    }
                    report.errors.push(format!(
                        "R9: module {mod_name:?}: instance {}.{} reads undriven net bit {}",
                        inst.name,
                        pin.name,
                        g.space.label(id)
                    ));
                }
            }
        }
    }

    // R13 — every OUTPUT port bit has a driver (warning).
    let mut r13 = 0usize;
    'r13: for p in module
        .ports
        .iter()
        .filter(|p| p.direction == Direction::Output)
    {
        for b in 0..p.width {
            if let Some(id) = g.space.id(&p.name, b) {
                let i = id as usize;
                if g.ndrivers[i] == 0 && !g.ext_driven[i] {
                    r13 += 1;
                    if r13 > MAX_REPORTED {
                        report.warnings.push(format!(
                            "R13: module {mod_name:?}: further undriven output bits suppressed"
                        ));
                        break 'r13;
                    }
                    report.warnings.push(format!(
                        "R13: module {mod_name:?}: output port bit {} is not driven",
                        g.space.label(id)
                    ));
                }
            }
        }
    }

    // R10 — combinational cycles.
    if g.edges_truncated {
        report.warnings.push(format!(
            "R10: module {mod_name:?}: more than {MAX_EDGES} dependency edges, cycle check skipped"
        ));
    } else if let Some(cycle) = find_cycle(g.space.total, &g.edges) {
        let path: Vec<String> = cycle.iter().map(|&i| g.space.label(i)).collect();
        report.errors.push(format!(
            "R10: module {mod_name:?}: combinational cycle {}",
            path.join(" -> ")
        ));
    }
    // A child whose summary overflowed makes cycles through its instances
    // invisible; say so instead of staying silent.
    for inst in &module.instances {
        if nl.modules.contains_key(&inst.cell_type)
            && !matches!(summaries.get(&inst.cell_type), Some(Some(_)))
        {
            report.warnings.push(format!(
                "R10: module {mod_name:?}: instance {:?} of {:?} has no combinational summary \
                 (size bound exceeded or recursive); cycles through it are not checked",
                inst.name, inst.cell_type
            ));
            break;
        }
    }
}

/// Labels of everything driving node `id`, found by rescanning the module.
/// Only called for the (few) nodes that violate R8.
fn drivers_of(g: &Graph, module: &Module, nl: &Netlist, id: u32) -> Vec<String> {
    let mut who = Vec::new();
    for p in module
        .ports
        .iter()
        .filter(|p| p.direction == Direction::Input)
    {
        if (0..p.width).any(|b| g.space.id(&p.name, b) == Some(id)) {
            who.push(format!("input port {}", p.name));
        }
    }
    for inst in &module.instances {
        for (pin, ids) in resolve_pins(&g.space, inst, nl) {
            if pin.dir == Direction::Output {
                for _ in ids.iter().filter(|&&x| x == id) {
                    who.push(format!("{}.{}", inst.name, pin.name));
                }
            }
        }
    }
    who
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
fn find_cycle(n: usize, edges: &[(u32, u32)]) -> Option<Vec<u32>> {
    let succ = Csr::new(n, edges.iter().copied());
    let pred = Csr::new(n, edges.iter().map(|&(f, t)| (t, f)));
    let mut indeg = vec![0u32; n];
    for &(_, t) in edges {
        indeg[t as usize] += 1;
    }
    let mut queue: Vec<u32> = (0..n as u32).filter(|&i| indeg[i as usize] == 0).collect();
    let mut removed = vec![false; n];
    while let Some(x) = queue.pop() {
        removed[x as usize] = true;
        for &y in succ.of(x as usize) {
            indeg[y as usize] -= 1;
            if indeg[y as usize] == 0 {
                queue.push(y);
            }
        }
    }
    let start = (0..n).find(|&i| !removed[i])? as u32;
    let mut pos: HashMap<u32, usize> = HashMap::new();
    let mut walk: Vec<u32> = Vec::new();
    let mut cur = start;
    loop {
        if let Some(&p) = pos.get(&cur) {
            let mut cyc: Vec<u32> = walk[p..].to_vec();
            cyc.reverse(); // we walked against the edges
            cyc.push(cyc[0]);
            return Some(cyc);
        }
        pos.insert(cur, walk.len());
        walk.push(cur);
        cur = *pred
            .of(cur as usize)
            .iter()
            .filter(|&&p| !removed[p as usize])
            .min()
            .expect("a surviving node has a surviving predecessor");
    }
}

/// Names of all modules that (transitively) instantiate themselves, sorted
/// (rule R11). A module is on such a cycle exactly when it lies in a strongly
/// connected component of the instantiation graph with more than one member,
/// or instantiates itself directly. One iterative Tarjan pass: O(modules +
/// instances), explicit stack, so neither a long chain nor a big cycle can
/// overflow the call stack or go quadratic.
pub(crate) fn recursive_modules(nl: &Netlist) -> Vec<&str> {
    let mut names: Vec<&str> = nl.modules.keys().map(String::as_str).collect();
    names.sort_unstable();
    let index: HashMap<&str, usize> = names.iter().enumerate().map(|(i, n)| (*n, i)).collect();
    let adj: Vec<Vec<usize>> = names
        .iter()
        .map(|n| child_modules(nl, n).into_iter().map(|c| index[c]).collect())
        .collect();

    let n = names.len();
    const UNSEEN: usize = usize::MAX;
    let mut order = vec![UNSEEN; n]; // DFS discovery number
    let mut low = vec![0usize; n];
    let mut on_stack = vec![false; n];
    let mut scc_stack: Vec<usize> = Vec::new();
    let mut counter = 0usize;
    let mut cyclic = vec![false; n];

    for root in 0..n {
        if order[root] != UNSEEN {
            continue;
        }
        // frames of (node, index of the next child to visit)
        let mut frames: Vec<(usize, usize)> = vec![(root, 0)];
        order[root] = counter;
        low[root] = counter;
        counter += 1;
        scc_stack.push(root);
        on_stack[root] = true;
        while let Some(&mut (v, ref mut next)) = frames.last_mut() {
            if *next < adj[v].len() {
                let w = adj[v][*next];
                *next += 1;
                if w == v {
                    cyclic[v] = true; // direct self-instantiation
                }
                if order[w] == UNSEEN {
                    order[w] = counter;
                    low[w] = counter;
                    counter += 1;
                    scc_stack.push(w);
                    on_stack[w] = true;
                    frames.push((w, 0));
                } else if on_stack[w] {
                    low[v] = low[v].min(order[w]);
                }
            } else {
                frames.pop();
                if let Some(&(parent, _)) = frames.last() {
                    low[parent] = low[parent].min(low[v]);
                }
                if low[v] == order[v] {
                    // v is the root of an SCC: pop it
                    let mut members = Vec::new();
                    loop {
                        let w = scc_stack.pop().expect("v is on the SCC stack");
                        on_stack[w] = false;
                        members.push(w);
                        if w == v {
                            break;
                        }
                    }
                    if members.len() > 1 {
                        for m in members {
                            cyclic[m] = true;
                        }
                    }
                }
            }
        }
    }
    (0..n).filter(|&i| cyclic[i]).map(|i| names[i]).collect()
}
