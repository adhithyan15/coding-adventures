//! Bit-level connectivity analysis: pin tables and validator rules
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
//! [`MAX_SUMMARY_STEPS`] search steps per summary, and whole-design totals of
//! each. When a bound is hit the affected R10 check is skipped and a
//! *warning* says so; it is never silently dropped and never allocates
//! without limit. Looking at a summary from the parent side costs steps too:
//! an instance opens a block of summary pairs only when *both* ports of
//! the block are connected on that instance, and every block and pair visited
//! is charged to the same step budget. An instance with nothing connected
//! costs nothing.
//!
//! The rules also keep their *output* bounded (see `diag.rs`).
//!
//! ## No per-instance copies of pin lists
//!
//! The pins of a cell type are the same for every instance of it. They are
//! gathered once per netlist into a [`CellTable`] (name -> index, borrowed
//! from the netlist) and every instance only does hash lookups for the pins
//! *it connects*. Copying or scanning the whole pin list per instance would
//! make a document with N instances of a cell with P ports cost N x P, which
//! is far more than the N + P characters the document is made of.

use std::collections::{HashMap, HashSet};

use crate::cells::BUILTIN_CELL_TYPES;
use crate::diag::{clip, Sink, MAX_DIAGNOSTICS_PER_RULE};
use crate::netlist::{Direction, Instance, Module, Netlist};

/// Most dependency edges one module's bit graph may hold.
const MAX_EDGES: usize = 1_000_000;
/// Most (input bit, output bit) pairs in one module summary.
const MAX_SUMMARY_PAIRS: usize = 200_000;
/// Most search steps spent building one module summary.
const MAX_SUMMARY_STEPS: u64 = 10_000_000;
/// Whole-design caps: the per-module bounds above are not cumulative, so a
/// design of many modules could still add up to unbounded work. Once one of
/// these runs out, remaining modules skip R10 (with a warning).
const MAX_TOTAL_EDGES: u64 = 5_000_000;
const MAX_TOTAL_PAIRS: u64 = 400_000;
const MAX_TOTAL_STEPS: u64 = 20_000_000;
/// Drivers named in one R8 message; the rest are summarised as "+N more".
const MAX_NAMED_DRIVERS: usize = 8;
/// Nodes of a combinational cycle named in an R10 message.
const MAX_NAMED_CYCLE: usize = 64;

/// A pin of a built-in cell or a port of a user module, borrowed from the
/// netlist (or from the static built-in table); copying it copies no string.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PinInfo<'a> {
    pub name: &'a str,
    pub dir: Direction,
    pub width: u32,
}

/// The pins of one cell type plus a name -> position index. For a user
/// module, position `i` is the module's `ports[i]`; on a duplicated port name
/// the first declaration is the one found by name.
pub(crate) struct PinTable<'a> {
    pub pins: Vec<PinInfo<'a>>,
    /// Positions (in `pins`) of the INPUT pins, so that a per-instance check
    /// of "is every input connected?" never walks the output pins: a module
    /// with 200 000 outputs instantiated 100 000 times would otherwise cost
    /// 20 000 000 000 steps for what the document spells in 12 MB.
    pub inputs: Vec<u32>,
    index: HashMap<&'a str, usize>,
}

impl<'a> PinTable<'a> {
    fn new(pins: Vec<PinInfo<'a>>) -> Self {
        let mut index = HashMap::with_capacity(pins.len());
        for (i, p) in pins.iter().enumerate() {
            index.entry(p.name).or_insert(i);
        }
        let inputs = pins
            .iter()
            .enumerate()
            .filter(|(_, p)| p.dir == Direction::Input)
            .map(|(i, _)| i as u32)
            .collect();
        Self {
            pins,
            inputs,
            index,
        }
    }

    /// The pin called `name`, with its position.
    pub fn get(&self, name: &str) -> Option<(usize, &PinInfo<'a>)> {
        let &i = self.index.get(name)?;
        Some((i, &self.pins[i]))
    }
}

/// Pin tables for every cell type of a netlist: user modules and built-ins
/// (a built-in wins on a name clash, as everywhere in this crate). Built once;
/// O(total ports) time and memory.
pub(crate) struct CellTable<'a> {
    map: HashMap<&'a str, PinTable<'a>>,
}

impl<'a> CellTable<'a> {
    pub fn new(nl: &'a Netlist) -> Self {
        let mut map = HashMap::with_capacity(nl.modules.len() + BUILTIN_CELL_TYPES.len());
        for (name, m) in &nl.modules {
            let pins = m
                .ports
                .iter()
                .map(|p| PinInfo {
                    name: p.name.as_str(),
                    dir: p.direction,
                    width: p.width,
                })
                .collect();
            map.insert(name.as_str(), PinTable::new(pins));
        }
        for (name, sig) in BUILTIN_CELL_TYPES.iter() {
            let mut pins: Vec<PinInfo<'a>> = Vec::new();
            for (list, dir) in [
                (sig.inputs, Direction::Input),
                (sig.outputs, Direction::Output),
            ] {
                pins.extend(list.iter().map(|n| PinInfo {
                    name: n,
                    dir,
                    width: sig.width(n),
                }));
            }
            map.insert(name, PinTable::new(pins));
        }
        Self { map }
    }

    /// Pins of `cell_type`; `None` means the type is unknown (rule R2).
    pub fn get(&self, cell_type: &str) -> Option<&PinTable<'a>> {
        self.map.get(cell_type)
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

    /// Node ids of the bits `bits` of `net` (`ids[i]` is `bits[i]`); `None` if
    /// the net is unknown or a bit is out of range. One hash lookup for the
    /// whole slice, not one per bit.
    fn ids(&self, net: &str, bits: &[u32]) -> Option<Vec<u32>> {
        let &(off, w) = self.base.get(net)?;
        bits.iter()
            .map(|&b| (b < w).then(|| (off + b as usize) as u32))
            .collect()
    }

    /// `(bit, node id)` for every bit of a declared port or net `name` that
    /// lies inside its first declaration, looked up once.
    fn bit_ids(&self, name: &str, width: u32) -> impl Iterator<Item = (u32, u32)> {
        let span = self.base.get(name).copied();
        (0..width).filter_map(move |b| {
            let (off, w) = span?;
            (b < w).then(|| (b, (off + b as usize) as u32))
        })
    }

    fn label(&self, id: u32) -> String {
        let id = id as usize;
        let k = self.starts.partition_point(|(o, _)| *o <= id) - 1;
        let (off, name) = &self.starts[k];
        format!("{}[{}]", clip(name), id - off)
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
    /// Sorted by (input port, output port, input bit, output bit), so that all
    /// pairs between the same two ports are adjacent.
    pairs: Vec<(u32, u32, u32, u32)>,
    /// One entry per (input port, output port) pair of ports that has any
    /// summary pair: `(output port, lo, hi)` with `pairs[lo..hi]` being the
    /// pairs between them.
    runs: Vec<(u32, usize, usize)>,
    /// `ranges[p]` is the slice of `runs` whose input port is `p` (empty for
    /// non-input ports). A parent walks only the runs of the input ports it
    /// connects, and opens a run only when the output port is connected too.
    ranges: Vec<(usize, usize)>,
    /// Output-port bits `(port index, bit)` that nothing inside the module
    /// drives (the R13 warning). An instance of the module does not really
    /// drive these bits, so its parent must not count them as driven:
    /// otherwise "valid" would not survive flattening, where the bit becomes
    /// a plain undriven net (R9).
    undriven: HashSet<(u32, u32)>,
}

type Summaries = HashMap<String, Option<Summary>>;

/// What is left of the whole-design analysis budget.
struct Budget {
    edges: u64,
    pairs: u64,
    steps: u64,
}

impl Budget {
    /// Spend `n` steps; `false` (and the budget emptied) when they do not fit.
    fn spend_steps(&mut self, n: u64) -> bool {
        if n > self.steps {
            self.steps = 0;
            return false;
        }
        self.steps -= n;
        true
    }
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

/// Instance pins that are validly connected, as `(pin position, pin, node
/// ids)` in pin order (`ids[i]` is pin bit `i`). Pins with broken
/// connections (reported by R4-R7) are skipped. Cost: O(this instance's
/// connections), independent of how many pins the cell type has.
fn resolve_pins<'a>(
    space: &BitSpace,
    inst: &Instance,
    table: &CellTable<'a>,
) -> Vec<(usize, PinInfo<'a>, Vec<u32>)> {
    let Some(cell) = table.get(&inst.cell_type) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, slice) in &inst.connections {
        let Some((idx, pin)) = cell.get(name) else {
            continue;
        };
        if slice.width() != pin.width {
            continue;
        }
        if let Some(ids) = space.ids(&slice.net, &slice.bits) {
            out.push((idx, *pin, ids));
        }
    }
    // HashMap order is arbitrary; pin order makes everything downstream
    // (diagnostics, edge order) deterministic.
    out.sort_unstable_by_key(|e| e.0);
    out
}

/// Append one edge unless a limit is reached (then mark the graph truncated).
fn add_edge(g: &mut Graph, budget: &mut Budget, e: (u32, u32)) -> bool {
    if g.edges.len() >= MAX_EDGES || budget.edges == 0 {
        g.edges_truncated = true;
        return false;
    }
    budget.edges -= 1;
    g.edges.push(e);
    true
}

fn build_graph(
    module: &Module,
    table: &CellTable,
    summaries: &Summaries,
    budget: &mut Budget,
) -> Graph {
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
        for (_, id) in g.space.bit_ids(&p.name, p.width) {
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
        let pins = resolve_pins(&g.space, inst, table);
        if pins.is_empty() {
            continue; // nothing validly connected: no driver, no edge
        }
        let tbuf = inst.cell_type == "TBUF";
        // Summaries describe user modules; a built-in of the same name wins.
        let summary = match summaries.get(&inst.cell_type) {
            Some(Some(sm)) if !BUILTIN_CELL_TYPES.contains_key(inst.cell_type.as_str()) => Some(sm),
            _ => None,
        };
        for (idx, pin, ids) in &pins {
            for (bit, &id) in ids.iter().enumerate() {
                let id = id as usize;
                if pin.dir == Direction::Output {
                    if let Some(sm) = summary {
                        if !sm.undriven.is_empty()
                            && sm.undriven.contains(&(*idx as u32, bit as u32))
                        {
                            continue; // not actually driven inside the child
                        }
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

        // Combinational edges. Once the graph is truncated no more edges are
        // wanted, but the loop above still has to count every driver.
        if g.edges_truncated {
            continue;
        }
        if BUILTIN_CELL_TYPES.contains_key(inst.cell_type.as_str()) {
            if is_sequential(&inst.cell_type) {
                continue;
            }
            'cell: for (_, _, ii) in pins.iter().filter(|(_, p, _)| p.dir == Direction::Input) {
                for (_, _, oi) in pins.iter().filter(|(_, p, _)| p.dir == Direction::Output) {
                    for &i in ii {
                        for &o in oi {
                            if !add_edge(&mut g, budget, (i, o)) {
                                break 'cell;
                            }
                        }
                    }
                }
            }
        } else if let Some(summary) = summary {
            // The child's summary, restricted to the ports this instance
            // connects: a run of pairs is opened only when BOTH of its ports
            // are connected, and every run and pair visited is charged one
            // step of the shared budget. An instance that connects no input
            // pin (or whose connected inputs reach only unconnected outputs)
            // therefore costs next to nothing, however big the summary is.
            let by_port: HashMap<usize, &Vec<u32>> =
                pins.iter().map(|(idx, _, ids)| (*idx, ids)).collect();
            'inst: for (ip, _, from_ids) in
                pins.iter().filter(|(_, p, _)| p.dir == Direction::Input)
            {
                // `ip` is a position in the child's own port list, which is
                // exactly what `ranges` is indexed by.
                let (rlo, rhi) = summary.ranges[*ip];
                for &(op, lo, hi) in &summary.runs[rlo..rhi] {
                    if !budget.spend_steps(1) {
                        g.edges_truncated = true;
                        break 'inst;
                    }
                    let Some(to_ids) = by_port.get(&(op as usize)) else {
                        continue;
                    };
                    if !budget.spend_steps((hi - lo) as u64) {
                        g.edges_truncated = true;
                        break 'inst;
                    }
                    for &(_, ib, _, ob) in &summary.pairs[lo..hi] {
                        let (Some(&f), Some(&t)) =
                            (from_ids.get(ib as usize), to_ids.get(ob as usize))
                        else {
                            continue;
                        };
                        if !add_edge(&mut g, budget, (f, t)) {
                            break 'inst;
                        }
                    }
                }
            }
        }
    }
    g
}

/// Which input-port bits of `module` combinationally reach which output-port
/// bits, by searching its bit graph. `None` when a bound is exceeded.
fn summarize(module: &Module, g: &Graph, budget: &mut Budget) -> Option<Summary> {
    if g.edges_truncated {
        return None;
    }
    let mut undriven = HashSet::new();
    let undriven_cap = MAX_SUMMARY_PAIRS.min(budget.pairs as usize);
    for (qi, q) in module.ports.iter().enumerate() {
        if q.direction != Direction::Output {
            continue;
        }
        for (ob, id) in g.space.bit_ids(&q.name, q.width) {
            let i = id as usize;
            if g.ndrivers[i] == 0 && !g.ext_driven[i] {
                undriven.insert((qi as u32, ob));
                // Checked as it grows, not after the loop: a module may have
                // millions of undriven output bits.
                if undriven.len() > undriven_cap {
                    budget.pairs = 0;
                    return None;
                }
            }
        }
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
    let mut ranges = vec![(0usize, 0usize); module.ports.len()];
    let mut runs: Vec<(u32, usize, usize)> = Vec::new();
    let mut stack: Vec<u32> = Vec::new();
    // Output ports only, each with its first node id and usable width looked
    // up ONCE here: the scan below runs per searched input bit and must not
    // hash a port name each time (23 MB of ports cost 12 s that way).
    let outputs: Vec<(u32, usize, u32)> = module
        .ports
        .iter()
        .enumerate()
        .filter(|(_, q)| q.direction == Direction::Output)
        .filter_map(|(qi, q)| {
            let &(off, w) = g.space.base.get(&q.name)?;
            Some((qi as u32, off, q.width.min(w)))
        })
        .collect();
    let pair_cap = MAX_SUMMARY_PAIRS.min(budget.pairs as usize);
    for (pi, p) in module.ports.iter().enumerate() {
        if p.direction != Direction::Input {
            continue;
        }
        let lo = pairs.len();
        for (b, start) in g.space.bit_ids(&p.name, p.width) {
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
            for &(qi, off, w) in &outputs {
                steps += u64::from(w).max(1);
                for ob in 0..w {
                    if stamp[off + ob as usize] == round {
                        pairs.push((pi as u32, b, qi, ob));
                        // checked as the list grows, not after the scan
                        if pairs.len() > pair_cap {
                            budget.steps = 0;
                            budget.pairs = 0;
                            return None;
                        }
                    }
                }
            }
            if steps > MAX_SUMMARY_STEPS.min(budget.steps) {
                budget.steps = 0;
                budget.pairs = 0;
                return None;
            }
        }
        // Group this input port's pairs by output port (see `Summary::runs`).
        let hi = pairs.len();
        pairs[lo..hi].sort_unstable_by_key(|&(_, ib, op, ob)| (op, ib, ob));
        let run_lo = runs.len();
        let mut k = lo;
        while k < hi {
            let op = pairs[k].2;
            let mut e = k;
            while e < hi && pairs[e].2 == op {
                e += 1;
            }
            runs.push((op, k, e));
            k = e;
        }
        ranges[pi] = (run_lo, runs.len());
    }
    budget.steps -= steps;
    budget.pairs -= pairs.len() as u64;
    Some(Summary {
        pairs,
        runs,
        ranges,
        undriven,
    })
}

/// Modules in an order where every module follows the modules it
/// instantiates (iterative DFS post-order; cycles are cut, R11 reports them).
fn post_order<'a>(nl: &'a Netlist, roots: &[&'a String]) -> Vec<&'a str> {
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

/// Run R8, R9, R13 and R10 on every module. Diagnostics go to `sink`, module
/// by module in children-first order (deterministic).
pub(crate) fn check_connectivity(
    nl: &Netlist,
    names: &[&String],
    table: &CellTable,
    sink: &mut Sink,
) {
    let mut summaries: Summaries = HashMap::new();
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
        let g = build_graph(module, table, &summaries, &mut budget);
        sink.begin(name);
        check_module(name, module, table, &g, &summaries, sink);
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
    }
}

/// Distinct user modules instantiated directly by module `m`, sorted. (A
/// built-in name means the built-in cell, so it is never a child module.)
fn child_modules<'a>(nl: &'a Netlist, m: &str) -> Vec<&'a str> {
    let mut v: Vec<&str> = nl.modules[m]
        .instances
        .iter()
        .filter(|i| {
            nl.modules.contains_key(&i.cell_type)
                && !BUILTIN_CELL_TYPES.contains_key(i.cell_type.as_str())
        })
        .map(|i| i.cell_type.as_str())
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

fn check_module(
    mod_name: &str,
    module: &Module,
    table: &CellTable,
    g: &Graph,
    summaries: &Summaries,
    sink: &mut Sink,
) {
    let m = clip(mod_name);

    // R8 — at most one driver per bit (a bus of only TBUFs may share a bit).
    // Looking stops one past the cap: enough for the sink to say "more".
    if sink.open("R8") {
        let bad: Vec<usize> = (0..g.space.total)
            .filter(|&i| g.ndrivers[i] > 1 && g.non_tbuf[i])
            .take(MAX_DIAGNOSTICS_PER_RULE + 1)
            .collect();
        let mut who = drivers_for(g, module, table, &bad);
        for &id in &bad {
            let (names, count) = who.remove(&(id as u32)).unwrap_or_default();
            let more = if count > names.len() {
                format!(", +{} more", count - names.len())
            } else {
                String::new()
            };
            if !sink.error("R8", || {
                format!(
                    "R8: module {m:?}: {} has {count} drivers ({}{more})",
                    g.space.label(id as u32),
                    names.join(", ")
                )
            }) {
                break;
            }
        }
    }

    // R9 — every bit read by a cell input pin has a driver.
    if sink.open("R9") {
        'r9: for inst in &module.instances {
            for (_, pin, ids) in resolve_pins(&g.space, inst, table) {
                if pin.dir != Direction::Input {
                    continue;
                }
                for id in ids {
                    let i = id as usize;
                    if g.ndrivers[i] == 0
                        && !g.ext_driven[i]
                        && !sink.error("R9", || {
                            format!(
                                "R9: module {m:?}: instance {}.{} reads undriven net bit {}",
                                clip(&inst.name),
                                clip(pin.name),
                                g.space.label(id)
                            )
                        })
                    {
                        break 'r9;
                    }
                }
            }
        }
    }

    // R13 — every OUTPUT port bit has a driver (warning).
    if sink.open_warn("R13") {
        'r13: for p in module
            .ports
            .iter()
            .filter(|p| p.direction == Direction::Output)
        {
            for (_, id) in g.space.bit_ids(&p.name, p.width) {
                let i = id as usize;
                if g.ndrivers[i] == 0
                    && !g.ext_driven[i]
                    && !sink.warn("R13", || {
                        format!(
                            "R13: module {m:?}: output port bit {} is not driven",
                            g.space.label(id)
                        )
                    })
                {
                    break 'r13;
                }
            }
        }
    }

    // R10 — combinational cycles.
    if g.edges_truncated {
        sink.warn("R10", || {
            format!("R10: module {m:?}: dependency-edge budget exhausted, cycle check skipped")
        });
    } else if let Some(cycle) = find_cycle(g.space.total, &g.edges) {
        sink.error("R10", || {
            // A cycle can be millions of nodes long; name only its start.
            let path: Vec<String> = cycle
                .iter()
                .take(MAX_NAMED_CYCLE + 1)
                .map(|&i| g.space.label(i))
                .collect();
            let more = if cycle.len() > MAX_NAMED_CYCLE + 1 {
                format!(" -> ... ({} nodes)", cycle.len() - 1)
            } else {
                String::new()
            };
            format!(
                "R10: module {m:?}: combinational cycle {}{more}",
                path.join(" -> ")
            )
        });
    }
    // A child whose summary overflowed makes cycles through its instances
    // invisible; say so instead of staying silent.
    if let Some(inst) = module.instances.iter().find(|i| {
        module_known(table, &i.cell_type) && !matches!(summaries.get(&i.cell_type), Some(Some(_)))
    }) {
        sink.warn("R10", || {
            format!(
                "R10: module {m:?}: instance {:?} of {:?} has no combinational summary \
                 (size bound exceeded or recursive); cycles through it are not checked",
                clip(&inst.name),
                clip(&inst.cell_type)
            )
        });
    }
}

/// Is `cell_type` a user module (not a built-in)? The summaries map only
/// holds user modules, so "known to the table but not built-in".
fn module_known(table: &CellTable, cell_type: &str) -> bool {
    table.get(cell_type).is_some() && !BUILTIN_CELL_TYPES.contains_key(cell_type)
}

/// For each node in `bad`: up to [`MAX_NAMED_DRIVERS`] driver labels and the
/// total driver count, found in ONE pass over the module (not one rescan per
/// node). Names are built only for the first few drivers of a node.
fn drivers_for(
    g: &Graph,
    module: &Module,
    table: &CellTable,
    bad: &[usize],
) -> HashMap<u32, (Vec<String>, usize)> {
    let mut who: HashMap<u32, (Vec<String>, usize)> =
        bad.iter().map(|&i| (i as u32, (Vec::new(), 0))).collect();
    if who.is_empty() {
        return who;
    }
    for p in module
        .ports
        .iter()
        .filter(|p| p.direction == Direction::Input)
    {
        for (_, id) in g.space.bit_ids(&p.name, p.width) {
            if let Some((names, count)) = who.get_mut(&id) {
                *count += 1;
                if names.len() < MAX_NAMED_DRIVERS {
                    names.push(format!("input port {}", clip(&p.name)));
                }
            }
        }
    }
    for inst in &module.instances {
        for (_, pin, ids) in resolve_pins(&g.space, inst, table) {
            if pin.dir != Direction::Output {
                continue;
            }
            for id in ids {
                if let Some((names, count)) = who.get_mut(&id) {
                    *count += 1;
                    if names.len() < MAX_NAMED_DRIVERS {
                        names.push(format!("{}.{}", clip(&inst.name), clip(pin.name)));
                    }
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
