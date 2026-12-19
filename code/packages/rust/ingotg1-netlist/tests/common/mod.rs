//! Shared test harness: an exhaustive combinational checker that returns `Result` (so the
//! sabotage tests can assert that a mutated netlist is *caught*), and a one-cell mutation
//! sweep. Modelled on `ingot4-netlist/tests/common`.
#![allow(dead_code)]

use gate_netlist_format::{Direction, Netlist, BUILTIN_CELL_TYPES};
use hardware_vm::hnl::HnlSimulator64;
use std::collections::HashSet;

/// Assert `nl` validates cleanly, and so does its flattened form.
pub fn assert_valid(nl: &Netlist) {
    let r = nl.validate();
    assert!(r.ok(), "validate errors: {:?}", r.errors);
    let flat = nl.flatten().expect("flatten");
    let r = flat.validate();
    assert!(r.ok(), "flat validate errors: {:?}", r.errors);
    assert_eq!(flat.modules.len(), 1);
}

/// Flattened cell count (flip-flops included).
pub fn cell_count(nl: &Netlist) -> usize {
    nl.flatten().unwrap().stats().total_cells
}

/// Flattened count of cells of type `kind`.
pub fn count_kind(nl: &Netlist, kind: &str) -> usize {
    nl.flatten()
        .unwrap()
        .stats()
        .cell_counts
        .iter()
        .filter(|(k, _)| k.as_str() == kind)
        .map(|(_, v)| *v)
        .sum()
}

/// Every combination of the input bits of a combinational netlist, in 64-wide batches. `ins`
/// and `outs` are `(port, width)`; `model` maps an input vector (one value per input port) to
/// the expected value of each output port. Returns the number of vectors enumerated, or the
/// first mismatch.
pub fn exhaustive(
    nl: &Netlist,
    ins: &[(&str, u32)],
    outs: &[(&str, u32)],
    model: &dyn Fn(&[u64]) -> Vec<u64>,
) -> Result<usize, String> {
    let mut sim = HnlSimulator64::new(nl).map_err(|e| format!("simulator: {e:?}"))?;
    let total: u32 = ins.iter().map(|x| x.1).sum();
    assert!(total <= 20, "too many input bits to enumerate");
    let n = 1usize << total;
    let mut enumerated = 0usize;
    let mut start = 0;
    while start < n {
        let k = (n - start).min(64);
        let vecs: Vec<Vec<u64>> = (0..k)
            .map(|l| {
                let idx = (start + l) as u64;
                let mut sh = 0;
                ins.iter()
                    .map(|&(_, w)| {
                        let v = (idx >> sh) & ((1u64 << w) - 1);
                        sh += w;
                        v
                    })
                    .collect()
            })
            .collect();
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
                let got = sim
                    .read_lane(name, l)
                    .map_err(|e| format!("read {name}: {e:?}"))?;
                if got != want[j] {
                    return Err(format!(
                        "output {name}: got {got:#x}, want {:#x}, inputs {v:?}",
                        want[j]
                    ));
                }
            }
            enumerated += 1;
        }
        start += k;
    }
    Ok(enumerated)
}

/// Every single-cell mutant of `nl` (flattened): each cell is rewritten, one at a time, to a
/// pin-compatible cell with a *different* function (AND<->OR, NAND<->NOR, NOT<->BUF, ...), and a
/// MUX2 gets its data inputs swapped. Returns `(description, mutant)`.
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
            "NOR2" => Some("NAND2"),
            "XOR2" => Some("XNOR2"),
            "XNOR2" => Some("XOR2"),
            "NOT" => Some("BUF"),
            "BUF" => Some("NOT"),
            _ => None,
        };
        let mut m = flat.clone();
        let inst = &mut m.modules.get_mut(&top).unwrap().instances[i];
        if let Some(to) = to {
            inst.cell_type = to.to_string();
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

/// True for an error that is an output *mismatch* (the check ran and the netlist differs
/// from the model), as opposed to a simulator construction, set or read failure.
pub fn is_mismatch(e: &str) -> bool {
    e.starts_with("output ") || e.starts_with("mismatch:")
}

/// Assert that `r` is a genuine mismatch and return its message; any other error (or a pass)
/// fails the test.
pub fn expect_mismatch(r: Result<usize, String>, what: &str) -> String {
    let e = r.expect_err(&format!("{what} must be caught"));
    assert!(is_mismatch(&e), "{what}: not a mismatch but an error: {e}");
    e
}

/// Run `check` on every single-cell mutant; return `(how many, the survivors)`. A mutant
/// counts as killed only by a genuine mismatch; any other error fails the test.
pub fn survivors(
    nl: &Netlist,
    check: &dyn Fn(&Netlist) -> Result<usize, String>,
) -> (usize, Vec<String>) {
    let all = mutants(nl);
    let total = all.len();
    let alive = all
        .into_iter()
        .filter(|(d, m)| match check(m) {
            Ok(_) => true,
            Err(e) => {
                assert!(is_mismatch(&e), "{d}: not a mismatch but an error: {e}");
                false
            }
        })
        .map(|(d, _)| d)
        .collect();
    (total, alive)
}

/// Every input combination of a combinational netlist with its outputs, in input-index order.
pub fn observe(
    nl: &Netlist,
    ins: &[(&str, u32)],
    outs: &[(&str, u32)],
) -> Vec<(Vec<u64>, Vec<u64>)> {
    let mut sim = HnlSimulator64::new(nl).expect("simulator");
    let total: u32 = ins.iter().map(|x| x.1).sum();
    let n = 1usize << total;
    let mut all = Vec::with_capacity(n);
    let mut start = 0;
    while start < n {
        let k = (n - start).min(64);
        let vecs: Vec<Vec<u64>> = (0..k)
            .map(|l| {
                let idx = (start + l) as u64;
                let mut sh = 0;
                ins.iter()
                    .map(|&(_, w)| {
                        let v = (idx >> sh) & ((1u64 << w) - 1);
                        sh += w;
                        v
                    })
                    .collect()
            })
            .collect();
        for (i, &(name, w)) in ins.iter().enumerate() {
            let lanes: Vec<u64> = (0..w)
                .map(|bit| (0..k).fold(0u64, |acc, l| acc | (((vecs[l][i] >> bit) & 1) << l)))
                .collect();
            sim.set_input_lanes(name, &lanes).expect("set");
        }
        for (l, v) in vecs.into_iter().enumerate() {
            let o = outs
                .iter()
                .map(|&(name, _)| sim.read_lane(name, l).expect("read"))
                .collect();
            all.push((v, o));
        }
        start += k;
    }
    all
}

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

/// The names of the (flattened) cells in the **backward cone** of the output ports named in
/// `ports` (`None` = every output port): a cell is in the cone if one of its output pins drives
/// a net bit that is needed, and then every one of its input pins (flip-flop `D` and reset pins
/// included) becomes needed in turn. Nothing else is computed: no value, no don't-care analysis,
/// only structural reachability.
pub fn cone(nl: &Netlist, ports: Option<&[&str]>) -> HashSet<String> {
    let flat = nl.flatten().expect("flatten");
    let m = &flat.modules[&flat.top];
    let mut need: HashSet<(String, u32)> = HashSet::new();
    for p in m.ports.iter().filter(|p| {
        p.direction == Direction::Output && ports.is_none_or(|l| l.contains(&p.name.as_str()))
    }) {
        for b in 0..p.width {
            need.insert((p.name.clone(), b));
        }
    }
    let mut live: HashSet<usize> = HashSet::new();
    loop {
        let mut changed = false;
        for (i, inst) in m.instances.iter().enumerate() {
            if live.contains(&i) {
                continue;
            }
            let Some(sig) = BUILTIN_CELL_TYPES.get(inst.cell_type.as_str()) else {
                continue;
            };
            let drives_needed = sig.outputs.iter().any(|pin| {
                inst.connections
                    .get(*pin)
                    .is_some_and(|s| s.bits.iter().any(|&b| need.contains(&(s.net.clone(), b))))
            });
            if drives_needed {
                live.insert(i);
                for pin in sig.inputs {
                    if let Some(s) = inst.connections.get(*pin) {
                        for &b in &s.bits {
                            need.insert((s.net.clone(), b));
                        }
                    }
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    m.instances
        .iter()
        .enumerate()
        .filter(|(i, _)| live.contains(i))
        .map(|(_, inst)| inst.name.clone())
        .collect()
}

/// The names of the cells of `nl` (flattened) that are **not** in [`cone`] of all output ports:
/// the backward cone is computed from the output ports through every input pin of every cell,
/// flip-flop `D` pins included, and a cell outside it drives nothing that any output port, or
/// any flip-flop that reaches one, can see. Mutating such a cell cannot change any port, so a
/// check on the ports cannot kill the mutant. This is structural reachability only.
pub fn dead_cells(nl: &Netlist) -> HashSet<String> {
    let live = cone(nl, None);
    let flat = nl.flatten().expect("flatten");
    flat.modules[&flat.top]
        .instances
        .iter()
        .map(|i| i.name.clone())
        .filter(|n| !live.contains(n))
        .collect()
}
