//! # Explaining the survivors
//!
//! A sweep that reports "86 survived" is half a result. This module sorts survivors into
//! the three kinds that are *not* harness gaps, with evidence a program can produce, and leaves
//! everything else as [`Explanation::Unexplained`], which the tests refuse:
//!
//! ```text
//!   ConstantNoOp   the fault sticks a cell at the constant it already always carries
//!                  (`BUF` of a `CONST_1` stuck at 1): the edited netlist is the same netlist.
//!                  Found by constant folding the whole netlist, so it is exact.
//!   DeadLogic      the cell's output reaches no flop and no output port, so no stimulus can
//!                  see it. Found structurally (`live_cells`). It is a finding about the design.
//!   Equivalent     the mutant is identical to the healthy chip, in every flop and pin before
//!                  and after one clock, on every state of the two probes below: the timing
//!                  probe covers every canonical beam position `(h', v')` (420,000 of them),
//!                  one tick each, at three fixed variants of instruction/mask/done/f with
//!                  hold 0, ROM 0 and the output flops at 0 (exhaustive over the positions,
//!                  not over the other state); the decode probe samples 256 bytes x mask x
//!                  done x slot x random registers (tested). The usual cause is a don't-care
//!                  by range: a decoder for `h' = 783` that ignores bit 5 still fires only at
//!                  783, because `783 + 32` is past the last column.
//! ```
//!
//! Each probe state is loaded into **both** a healthy and a mutated simulator; both are ticked once
//! and every flop and every pin word must match, before and after the edge. One tick is exactly
//! the combinational next-state function, so agreement on all probe states means the mutated
//! cell's function differs from the healthy one on none of them.

use std::collections::HashMap;

use gate_netlist_format::{Netlist, BUILTIN_CELL_TYPES};
use ingotg1_isa::state::ArrayScalar;
use ingotg1_netlist::{pin, TopGpu};

use crate::beam::{Beam, H_TOTAL, V_TOTAL};
use crate::error::LockstepError;
use crate::mirror::Mirror;
use crate::mutation::{live_cells, plan, with_mutation, Fault, Survivor};
use crate::reference::{flop_words, Layout};
use crate::rng::Rng;
use crate::scenario::MAX_SCENARIOS;

/// Why a survivor is not a gap in the harness (or that nobody knows yet).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Explanation {
    /// The fault sticks a cell at the constant it always carries: not a fault at all.
    ConstantNoOp,
    /// The cell drives nothing that is ever observed.
    DeadLogic,
    /// Identical to the healthy chip on every state of the named probes.
    Equivalent(Vec<&'static str>),
    /// Nothing above explains it: a candidate gap in the stimulus.
    Unexplained(String),
}

/// A set of start states (each a full flop word vector for 64 simulator lanes).
pub struct Probe {
    /// What the probe covers.
    pub name: &'static str,
    /// The states.
    pub states: Vec<Vec<u64>>,
}

/// Every canonical position `(h', v')` (`800 x 525`), at three variants of the executing
/// instruction (`RDS r0,X` with all lanes active, `RDS r0,Y` with masked lanes, `RDS r0,F` with
/// masked lanes and `done` set), the three variants carrying the frame counters 255, 90 and 0, with
/// hold 0, ROM 0 and the output flops at 0. One tick from each state shows the next-state function
/// of the timing glue **on those variants**: `g`, `y`, the strobes, `f`, the slot decodes.
pub fn timing_probe(layout: &Layout) -> Probe {
    let mut states = Vec::new();
    let variants: [(u8, bool, bool, u8); 3] = [
        (0xD0, false, false, 0xFF),
        (0xD1, true, false, 0x5A),
        (0xD2, true, true, 0x00),
    ];
    for (ir, moff, done, f) in variants {
        let mut array = ArrayScalar::default();
        for lane in &mut array.lanes {
            lane.moff = moff;
        }
        array.done = done;
        let positions: Vec<Beam> = (0..V_TOTAL)
            .flat_map(|v| (0..H_TOTAL).map(move |h| Beam { h, v, f }))
            .collect();
        for chunk in positions.chunks(MAX_SCENARIOS) {
            let mirrors: Vec<Mirror> = chunk.iter().map(|&b| Mirror::new(array, ir, b)).collect();
            states.push(flop_words(&mirrors, layout));
        }
    }
    Probe {
        name: "every beam position (h', v')",
        states,
    }
}

/// All 256 instruction bytes x mask (all active / all masked) x `done` x slot (0 and 7) x four
/// random register files, at an arbitrary beam position.
pub fn decode_probe(layout: &Layout) -> Probe {
    let mut mirrors = Vec::new();
    let mut rng = Rng::new(0xDEC0DE);
    for byte in 0..=255u8 {
        for moff in [false, true] {
            for done in [false, true] {
                for h in [0u16, 7] {
                    for _ in 0..4 {
                        let mut array = ArrayScalar::default();
                        for lane in &mut array.lanes {
                            for r in &mut lane.r {
                                *r = rng.byte();
                            }
                            lane.moff = moff;
                            lane.c = rng.byte() & 63;
                            lane.d = rng.byte() & 63;
                        }
                        array.done = done;
                        mirrors.push(Mirror::new(array, byte, Beam { h, v: 33, f: 9 }));
                    }
                }
            }
        }
    }
    Probe {
        name: "every instruction byte x mask x done x slot x registers",
        states: mirrors
            .chunks(MAX_SCENARIOS)
            .map(|c| flop_words(c, layout))
            .collect(),
    }
}

fn pins_of(gpu: &TopGpu) -> Result<Vec<Vec<u64>>, LockstepError> {
    [pin::UO_OUT, pin::UIO_OUT, pin::UIO_OE]
        .iter()
        .map(|p| gpu.sim().read_lanes(p).map_err(LockstepError::from))
        .collect()
}

/// True if `mutant` and `healthy` agree on every state of `probe` (flops and pins, before and
/// after one clock).
pub fn equivalent_on(
    healthy: &Netlist,
    mutant: &Netlist,
    probe: &Probe,
) -> Result<bool, LockstepError> {
    let roms = vec![[0u8; 16]; MAX_SCENARIOS];
    let mut a = TopGpu::new(healthy, &roms)?;
    let mut b = TopGpu::new(mutant, &roms)?;
    for state in &probe.states {
        for g in [&mut a, &mut b] {
            g.release()?;
            g.sim_mut().load_state(state)?;
        }
        if pins_of(&a)? != pins_of(&b)? || a.sim().state() != b.sim().state() {
            return Ok(false);
        }
        a.tick()?;
        b.tick()?;
        if pins_of(&a)? != pins_of(&b)? || a.sim().state() != b.sim().state() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The constant each instance's output always carries, if constant folding finds one.
pub fn constant_outputs(flat: &Netlist) -> Vec<Option<bool>> {
    let Some(top) = flat.modules.get(&flat.top) else {
        return Vec::new();
    };
    let mut known: HashMap<(String, u32), bool> = HashMap::new();
    let mut out = vec![None; top.instances.len()];
    loop {
        let mut changed = false;
        for (i, inst) in top.instances.iter().enumerate() {
            if out[i].is_some() || !BUILTIN_CELL_TYPES.contains_key(inst.cell_type.as_str()) {
                continue;
            }
            let input = |pin: &str| -> Option<bool> {
                let s = inst.connections.get(pin)?;
                known.get(&(s.net.clone(), *s.bits.first()?)).copied()
            };
            let value = match inst.cell_type.as_str() {
                "CONST_0" => Some(false),
                "CONST_1" => Some(true),
                "BUF" => input("A"),
                "NOT" => input("A").map(|a| !a),
                "AND2" | "AND3" | "AND4" | "OR2" | "OR3" | "OR4" | "NAND2" | "NAND3" | "NAND4"
                | "NOR2" | "NOR3" | "NOR4" | "XOR2" | "XNOR2" => fold_gate(&inst.cell_type, &input),
                _ => None,
            };
            if let (Some(v), Some(y)) = (value, inst.connections.get("Y")) {
                if let Some(&bit) = y.bits.first() {
                    known.insert((y.net.clone(), bit), v);
                    out[i] = Some(v);
                    changed = true;
                }
            }
        }
        if !changed {
            return out;
        }
    }
}

/// A gate's output when all its inputs are constant.
fn fold_gate(kind: &str, input: &dyn Fn(&str) -> Option<bool>) -> Option<bool> {
    let pins: &[&str] = match kind {
        "AND2" | "OR2" | "NAND2" | "NOR2" | "XOR2" | "XNOR2" => &["A", "B"],
        "AND3" | "OR3" | "NAND3" | "NOR3" => &["A", "B", "C"],
        _ => &["A", "B", "C", "D"],
    };
    let vals: Vec<bool> = pins.iter().map(|p| input(p)).collect::<Option<_>>()?;
    let and = vals.iter().all(|&v| v);
    let or = vals.iter().any(|&v| v);
    let xor = vals.iter().filter(|&&v| v).count() % 2 == 1;
    Some(match kind {
        k if k.starts_with("AND") => and,
        k if k.starts_with("NAND") => !and,
        k if k.starts_with("OR") => or,
        k if k.starts_with("NOR") => !or,
        k if k.starts_with("XNOR") => !xor,
        _ => xor,
    })
}

/// The indices of the plan that are no-op edits: a stuck-at-`v` of a cell whose output constant
/// folding shows to be `v` already. Over the **whole** plan, not only the survivors, so a test
/// can assert that no such edit was ever counted as killed (a killed no-op would mean the
/// harness flags a healthy chip).
pub fn noop_indices(healthy: &Netlist) -> Result<Vec<usize>, LockstepError> {
    let flat = healthy
        .flatten()
        .map_err(|e| LockstepError::Mutation(format!("flatten: {e:?}")))?;
    let consts = constant_outputs(&flat);
    Ok(plan(&flat)
        .iter()
        .enumerate()
        .filter(|(_, m)| matches!(m.fault, Fault::Stuck(v) if consts[m.cell] == Some(v)))
        .map(|(i, _)| i)
        .collect())
}

/// Explain every survivor with the two full probes ([`timing_probe`] and [`decode_probe`]).
/// Slow (about a second per live survivor in release): the sweep's report calls it once.
pub fn classify(
    healthy: &Netlist,
    survivors: &[Survivor],
) -> Result<Vec<(Survivor, Explanation)>, LockstepError> {
    let layout = Layout::chip()?;
    classify_with(
        healthy,
        survivors,
        &[timing_probe(&layout), decode_probe(&layout)],
    )
}

/// As [`classify`], with the probes the caller chooses (a test uses small ones).
pub fn classify_with(
    healthy: &Netlist,
    survivors: &[Survivor],
    probes: &[Probe],
) -> Result<Vec<(Survivor, Explanation)>, LockstepError> {
    let mut flat = healthy
        .flatten()
        .map_err(|e| LockstepError::Mutation(format!("flatten: {e:?}")))?;
    let consts = constant_outputs(&flat);
    let live = live_cells(&flat);
    let full = plan(&flat);
    let mut out = Vec::new();
    for s in survivors {
        let m = full
            .get(s.index)
            .ok_or_else(|| LockstepError::Mutation(format!("mutation {} out of range", s.index)))?
            .clone();
        let why = if matches!(m.fault, Fault::Stuck(v) if consts[m.cell] == Some(v)) {
            Explanation::ConstantNoOp
        } else if !live[m.cell] {
            Explanation::DeadLogic
        } else {
            let mut names = Vec::new();
            let mut verdict = None;
            for p in probes {
                let same = with_mutation(&mut flat, &m, |net| equivalent_on(healthy, net, p))?;
                if same {
                    names.push(p.name);
                } else {
                    verdict = Some(format!(
                        "shows a difference on a state of the probe {:?}",
                        p.name
                    ));
                    break;
                }
            }
            match verdict {
                None => Explanation::Equivalent(names),
                Some(v) => Explanation::Unexplained(v),
            }
        };
        out.push((s.clone(), why));
    }
    Ok(out)
}
