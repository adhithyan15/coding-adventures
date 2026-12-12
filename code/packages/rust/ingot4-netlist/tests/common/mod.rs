//! Shared test harness: a seeded RNG, 64-lane combinational and sequential
//! checkers that return `Result` (so the *sabotage* tests can assert that a
//! mutated netlist is caught), and the one-cell mutators the sabotage tests use.
#![allow(dead_code)]

use gate_netlist_format::Netlist;
use hardware_vm::hnl::HnlSimulator64;

/// Which representation of a block a test builds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Inline,
    Module,
}

pub const FORMS: [Form; 2] = [Form::Inline, Form::Module];

/// xorshift64*: tiny deterministic generator (the seed is supplied by the test).
pub struct Rng(pub u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

pub fn mask(w: u32) -> u64 {
    if w >= 64 {
        u64::MAX
    } else {
        (1u64 << w) - 1
    }
}

/// Assert `nl` validates cleanly, and so does its flattened form.
pub fn assert_valid(nl: &Netlist) {
    let r = nl.validate();
    assert!(r.ok(), "validate errors: {:?}", r.errors);
    let flat = nl.flatten().expect("flatten");
    let r = flat.validate();
    assert!(r.ok(), "flat validate errors: {:?}", r.errors);
    assert_eq!(flat.modules.len(), 1);
}

/// Flattened cell count (flops included).
pub fn cell_count(nl: &Netlist) -> usize {
    nl.flatten().unwrap().stats().total_cells
}

/// Flattened count of flip-flop cells.
pub fn flop_count(nl: &Netlist) -> usize {
    let stats = nl.flatten().unwrap().stats();
    stats
        .cell_counts
        .iter()
        .filter(|(k, _)| k.starts_with("DFF"))
        .map(|(_, v)| *v)
        .sum()
}

/// Which input vectors a combinational check uses.
#[derive(Clone, Copy)]
pub enum Vectors {
    /// Every combination of the input bits (total width must be <= 20).
    Exhaustive,
    /// `n` seeded random vectors.
    Random(usize, u64),
}

/// Check a combinational netlist against `model` (inputs -> expected outputs).
/// `ins`/`outs` are `(port, width)`.  Returns the first mismatch as `Err`.
pub fn comb_check(
    nl: &Netlist,
    ins: &[(&str, u32)],
    outs: &[(&str, u32)],
    vectors: Vectors,
    model: &dyn Fn(&[u64]) -> Vec<u64>,
) -> Result<(), String> {
    let mut sim = HnlSimulator64::new(nl).map_err(|e| format!("simulator: {e:?}"))?;
    let total: u32 = ins.iter().map(|x| x.1).sum();
    let n = match vectors {
        Vectors::Exhaustive => {
            assert!(total <= 20);
            1usize << total
        }
        Vectors::Random(n, _) => n,
    };
    let mut rng = Rng::new(match vectors {
        Vectors::Random(_, s) => s,
        Vectors::Exhaustive => 0,
    });
    let mut start = 0;
    while start < n {
        let k = (n - start).min(64);
        let mut vecs: Vec<Vec<u64>> = Vec::with_capacity(k);
        for l in 0..k {
            let idx = (start + l) as u64;
            let mut v = Vec::new();
            let mut sh = 0;
            for &(_, w) in ins {
                v.push(match vectors {
                    Vectors::Exhaustive => (idx >> sh) & mask(w),
                    Vectors::Random(..) => rng.next() & mask(w),
                });
                sh += w;
            }
            vecs.push(v);
        }
        for (i, &(name, w)) in ins.iter().enumerate() {
            let lanes: Vec<u64> = (0..w)
                .map(|bit| (0..k).fold(0u64, |acc, l| acc | (((vecs[l][i] >> bit) & 1) << l)))
                .collect();
            sim.set_input_lanes(name, &lanes)
                .map_err(|e| format!("set {name}: {e:?}"))?;
        }
        for (l, v) in vecs.iter().enumerate() {
            let want = model(v);
            for (j, &(name, _)) in outs.iter().enumerate() {
                let got = sim.read_lane(name, l).map_err(|e| format!("read: {e:?}"))?;
                if got != want[j] {
                    return Err(format!(
                        "output {name}: got {got:#x}, want {:#x}, inputs {v:?}",
                        want[j]
                    ));
                }
            }
        }
        start += k;
    }
    Ok(())
}

/// A per-lane reference model of a sequential block.
pub trait Model {
    /// Outputs given the current inputs (handles async reset first).
    fn outputs(&mut self, ins: &[u64]) -> Vec<u64>;
    /// Advance by one rising clock edge with the same inputs.
    fn clock(&mut self, ins: &[u64]);
}

/// Stimulus description for one input port.
pub struct SeqIn {
    pub name: &'static str,
    pub width: u32,
    /// Probability of a 1 bit is `2^-(sparse + 1)`: `sparse + 1` random
    /// words are ANDed (so 0 gives one half, uniform).
    pub sparse: u32,
}

pub fn si(name: &'static str, width: u32, sparse: u32) -> SeqIn {
    SeqIn {
        name,
        width,
        sparse,
    }
}

/// Run `cycles` clock cycles of 64 independent random sequences on `nl`,
/// comparing every output after the inputs settle and before each edge.
pub fn seq_check<M: Model>(
    nl: &Netlist,
    ins: &[SeqIn],
    outs: &[&str],
    cycles: usize,
    seed: u64,
    mk: &dyn Fn() -> M,
) -> Result<(), String> {
    let mut sim = HnlSimulator64::new(nl).map_err(|e| format!("simulator: {e:?}"))?;
    let mut models: Vec<M> = (0..64).map(|_| mk()).collect();
    let mut rng = Rng::new(seed);
    for cyc in 0..cycles {
        let mut vals = vec![vec![0u64; ins.len()]; 64];
        for (i, inp) in ins.iter().enumerate() {
            let lanes: Vec<u64> = (0..inp.width)
                .map(|_| (0..=inp.sparse).fold(u64::MAX, |a, _| a & rng.next()))
                .collect();
            for (bit, lane) in lanes.iter().enumerate() {
                for (l, v) in vals.iter_mut().enumerate() {
                    v[i] |= ((lane >> l) & 1) << bit;
                }
            }
            sim.set_input_lanes(inp.name, &lanes)
                .map_err(|e| format!("set {}: {e:?}", inp.name))?;
        }
        for (l, m) in models.iter_mut().enumerate() {
            let want = m.outputs(&vals[l]);
            for (j, name) in outs.iter().enumerate() {
                let got = sim
                    .read_lane(name, l)
                    .map_err(|e| format!("read {name}: {e:?}"))?;
                if got != want[j] {
                    return Err(format!(
                        "cycle {cyc} lane {l} output {name}: got {got:#x}, want {:#x}, inputs {:?}",
                        want[j], vals[l]
                    ));
                }
            }
        }
        sim.tick("clk").map_err(|e| format!("tick: {e:?}"))?;
        for (l, m) in models.iter_mut().enumerate() {
            m.clock(&vals[l]);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// One-cell mutators for the sabotage tests
// ---------------------------------------------------------------------------

/// Flatten `nl` and rewrite the `nth` cell of type `from` (in instance order,
/// counting from 0) to type `to`.  `None` if there is no such cell.
pub fn retype_cell(nl: &Netlist, from: &str, to: &str, nth: usize) -> Option<Netlist> {
    let mut flat = nl.flatten().ok()?;
    let top = flat.top.clone();
    let m = flat.modules.get_mut(&top)?;
    let mut seen = 0;
    for inst in m.instances.iter_mut() {
        if inst.cell_type == from {
            if seen == nth {
                inst.cell_type = to.to_string();
                return Some(flat);
            }
            seen += 1;
        }
    }
    None
}

/// Flatten `nl` and turn the `nth` `DFF_R` into a plain `DFF` (the reset pin is
/// dropped: "forgot to reset this flop").
pub fn drop_reset(nl: &Netlist, nth: usize) -> Option<Netlist> {
    let mut flat = nl.flatten().ok()?;
    let top = flat.top.clone();
    let m = flat.modules.get_mut(&top)?;
    let mut seen = 0;
    for inst in m.instances.iter_mut() {
        if inst.cell_type == "DFF_R" {
            if seen == nth {
                inst.cell_type = "DFF".to_string();
                inst.connections.remove("R");
                return Some(flat);
            }
            seen += 1;
        }
    }
    None
}

/// How many cells of type `kind` the flattened netlist holds.
pub fn count_kind(nl: &Netlist, kind: &str) -> usize {
    nl.flatten()
        .unwrap()
        .modules
        .values()
        .next()
        .unwrap()
        .instances
        .iter()
        .filter(|i| i.cell_type == kind)
        .count()
}
pub mod lockstep;
pub mod oracle;

/// Every single-cell mutant of `nl` (flattened): each cell is rewritten, one at
/// a time, to a pin-compatible cell with a *different* function (AND<->OR,
/// NAND->NOR, XOR<->XNOR, NOT<->BUF, CONST_0<->CONST_1), a MUX2 gets its data
/// inputs swapped, and a DFF_R loses its reset.  Returns `(description, mutant)`.
pub fn mutants(nl: &Netlist) -> Vec<(String, Netlist)> {
    let flat = nl.flatten().expect("flatten");
    let top = flat.top.clone();
    let n = flat.modules[&top].instances.len();
    let mut out = Vec::new();
    for i in 0..n {
        let (name, kind) = {
            let inst = &flat.modules[&top].instances[i];
            (inst.name.clone(), inst.cell_type.clone())
        };
        let to = match kind.as_str() {
            "AND2" => Some("OR2"),
            "AND3" => Some("OR3"),
            "AND4" => Some("OR4"),
            "OR2" => Some("AND2"),
            "OR3" => Some("AND3"),
            "OR4" => Some("AND4"),
            "NAND2" => Some("NOR2"),
            "NAND3" => Some("NOR3"),
            "NAND4" => Some("NOR4"),
            "NOR2" => Some("NAND2"),
            "NOR3" => Some("NAND3"),
            "NOR4" => Some("NAND4"),
            "XOR2" => Some("XNOR2"),
            "XNOR2" => Some("XOR2"),
            "NOT" => Some("BUF"),
            "BUF" => Some("NOT"),
            "CONST_0" => Some("CONST_1"),
            "CONST_1" => Some("CONST_0"),
            "DFF_R" => Some("DFF"),
            _ => None,
        };
        let mut m = flat.clone();
        let inst = &mut m.modules.get_mut(&top).unwrap().instances[i];
        if let Some(to) = to {
            inst.cell_type = to.to_string();
            if kind == "DFF_R" {
                inst.connections.remove("R");
            }
            out.push((format!("{name}: {kind}->{to}"), m));
        } else if kind == "MUX2" {
            let a = inst.connections.remove("A");
            let b = inst.connections.remove("B");
            if let (Some(a), Some(b)) = (a, b) {
                inst.connections.insert("A".into(), b);
                inst.connections.insert("B".into(), a);
            }
            out.push((format!("{name}: MUX2 data inputs swapped"), m));
        }
    }
    out
}

/// Run `check` on every single-cell mutant; return the descriptions of those it
/// did NOT catch (the survivors).
pub fn survivors(
    nl: &Netlist,
    check: &dyn Fn(&Netlist) -> Result<(), String>,
) -> (usize, Vec<String>) {
    let all = mutants(nl);
    let total = all.len();
    let mut alive = Vec::new();
    for (desc, m) in all {
        if check(&m).is_ok() {
            alive.push(desc);
        }
    }
    (total, alive)
}

pub mod blocks;

/// Cells of the flattened netlist whose output never reaches an output port
/// (not even through flops): dead logic.  Mutating a dead cell cannot be
/// observed, so the sabotage sweeps require `survivors ⊆ dead_cells`.
pub fn dead_cells(nl: &Netlist) -> Vec<String> {
    use std::collections::{HashMap, HashSet};
    let flat = nl.flatten().expect("flatten");
    let m = &flat.modules[&flat.top];
    // net bit -> driving instance index
    let mut driver: HashMap<(String, u32), usize> = HashMap::new();
    for (i, inst) in m.instances.iter().enumerate() {
        for (pin, sl) in &inst.connections {
            if pin == "Y" || pin == "Q" {
                for &bit in &sl.bits {
                    driver.insert((sl.net.clone(), bit), i);
                }
            }
        }
    }
    let mut live: HashSet<usize> = HashSet::new();
    let mut work: Vec<(String, u32)> = Vec::new();
    for p in &m.ports {
        if matches!(p.direction, gate_netlist_format::Direction::Output) {
            for bit in 0..p.width {
                work.push((p.name.clone(), bit));
            }
        }
    }
    while let Some(key) = work.pop() {
        if let Some(&i) = driver.get(&key) {
            if live.insert(i) {
                for (pin, sl) in &m.instances[i].connections {
                    if pin != "Y" && pin != "Q" {
                        for &bit in &sl.bits {
                            work.push((sl.net.clone(), bit));
                        }
                    }
                }
            }
        }
    }
    m.instances
        .iter()
        .enumerate()
        .filter(|(i, _)| !live.contains(i))
        .map(|(_, inst)| inst.name.clone())
        .collect()
}
