//! # The `dbg` pin of the whole CPU: a combinational claim on the netlist with its state cut
//!
//! The refinement of `cpu_spec.rs` compares the pins `rom_addr`, `cy`, `halted` and `phase` at
//! each clock. It cannot compare `dbg` (the debug peek, PF46 section 7.4, PF46d section 9):
//!
//! ```text
//!   dbg  =  halted ?  R[ rom_data[3:0] ]  :  ACC
//! ```
//!
//! While the machine is halted the pin reads the register chosen by the **same clock's**
//! `rom_data`, so the value of `dbg` at clock `k` depends on the ROM byte of clock `k`. The
//! refinement's `obs_k` may read only the clocks before `k` (the ROM has zero latency, and the
//! engine checks the cone), so no observation can say this. It is a statement about one
//! combinational function of the state and the inputs, and `hw-proof` already has a claim for
//! that: `comb-equiv` (VER18 5.1). A comb claim needs a netlist without flops, so the claim is
//! stated on the CPU netlist **with its state cut**.
//!
//! ## The cut
//!
//! [`dbg_cut`] is a mechanical transformation of the flat CPU netlist, nothing hand-built:
//!
//! ```text
//!   inputs   clk rst rom_data test       +   q  (one new input port, one bit per flop)
//!   flops    none: flop k's output id is now input bit k of q
//!   cells    all of them, unchanged
//!   outputs  dbg only
//! ```
//!
//! A flat netlist numbers its ids `consts, inputs, flops, cells`. The new port `q` is appended
//! after the old inputs, so the id of bit `k` of `q` is `2 + IB + k`: exactly the id the
//! netlist already used for the output of flop `k`. No cell is edited or renumbered; the flops
//! simply stop being storage and become free inputs. The claim therefore covers **every**
//! state, reachable or not, which is more than the CPU needs. `tests/cpu_dbg.rs` simulates the
//! cut and the full netlist on random states and inputs and compares `dbg`.
//!
//! ## What is claimed
//!
//! For every `rom_data`, every state (the flops of the cut, found by name in the full netlist
//! with [`crate::cpu_spec::TopLayout`]):
//!
//! ```text
//!   dbg = IF halted THEN R[rom_data[3:0]] ELSE ACC
//! ```
//!
//! There are 82 input bits that matter and the miter is a SAT miter with a DRAT certificate,
//! rung `checked`; it is not enumerable, and no model sibling is claimed.

use hnl_flat::{FlatNetlist, InputPort};
use hw_proof::{BvDomain, Claim, Spec, SpecIo, SpecOut};

use crate::cpu_spec::{TopLayout, PORT_ROM};

/// The name of the new input port that carries the cut state.
pub const STATE_PORT: &str = "q";

/// The index of the state port in the cut netlist: after `clk rst rom_data test`.
pub const PORT_STATE: usize = 4;

/// The CPU netlist `net` with its flops turned into the inputs `q`, keeping only the `dbg`
/// output (module documentation).
pub fn dbg_cut(net: &FlatNetlist) -> Result<FlatNetlist, String> {
    let dbg = net
        .outputs
        .iter()
        .find(|p| p.name == "dbg")
        .ok_or("the CPU has no dbg port")?;
    let flops = u32::try_from(net.flops.len()).map_err(|_| "too many flops".to_string())?;
    let mut inputs = net.inputs.clone();
    inputs.push(InputPort {
        name: STATE_PORT.to_string(),
        width: flops,
    });
    let first_cell = net.first_cell_id();
    Ok(FlatNetlist {
        top: format!("{}_dbg_cut", net.top),
        inputs,
        outputs: vec![dbg.clone()],
        flops: Vec::new(),
        cells: net.cells.clone(),
        // Only the symbols of cells survive: a flop's symbol would now name an input id.
        symbols: net
            .symbols
            .iter()
            .filter(|s| u64::from(s.id) >= first_cell)
            .cloned()
            .collect(),
    })
}

/// A deliberately wrong statement of the pin, for the test of the test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DbgRule {
    /// The peek as PF46d section 9 states it.
    Correct,
    /// The mux the wrong way round: the register while running, the accumulator while halted.
    Swapped,
    /// The peek reads the register named by the **instruction register** (the running
    /// index), not by the ROM pins.
    PeeksByIr,
}

/// The specification of `dbg` (module documentation), with the bit positions of the flops it
/// reads.
#[derive(Clone, Debug)]
pub struct DbgSpec {
    halted: usize,
    acc: Vec<usize>,
    regs: Vec<Vec<usize>>,
    ir_lo: Vec<usize>,
    rule: DbgRule,
}

impl DbgSpec {
    /// The specification for the layout of the CPU netlist.
    pub fn of(l: &TopLayout) -> DbgSpec {
        DbgSpec {
            halted: l.halted,
            acc: l.acc.clone(),
            regs: l.regs.clone(),
            ir_lo: l.ir[..4].to_vec(),
            rule: DbgRule::Correct,
        }
    }

    /// The same specification with a wrong rule (a test of the test).
    pub fn with_rule(mut self, rule: DbgRule) -> DbgSpec {
        self.rule = rule;
        self
    }
}

/// The bits `at` of `q`, LSB first, as one vector.
fn gather<D: BvDomain>(d: &mut D, q: &D::V, at: &[usize]) -> D::V {
    let mut v = d.bit(q, at[0]);
    for &b in &at[1..] {
        let bit = d.bit(q, b);
        v = d.concat(&bit, &v);
    }
    v
}

impl Spec for DbgSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        let q = &io.inputs[PORT_STATE];
        let halted = d.bit(q, self.halted);
        let acc = gather(d, q, &self.acc);
        let index = match self.rule {
            DbgRule::PeeksByIr => gather(d, q, &self.ir_lo),
            _ => d.slice(&io.inputs[PORT_ROM], 3, 0),
        };
        let mut peek = gather(d, q, &self.regs[0]);
        for (r, bits) in self.regs.iter().enumerate().skip(1) {
            let r_is = d.constant(4, r as u128);
            let hit = d.eq(&index, &r_is);
            let value = gather(d, q, bits);
            peek = d.mux(&hit, &value, &peek);
        }
        let shown = match self.rule {
            DbgRule::Swapped => d.mux(&halted, &acc, &peek),
            _ => d.mux(&halted, &peek, &acc),
        };
        SpecOut {
            outputs: vec![shown],
            next: None,
        }
    }
}

/// The id of the `dbg` claim of the CPU at width `w`.
pub fn dbg_id(w: usize) -> String {
    format!("{}/dbg", crate::cpu::cpu_id(w))
}

/// The text the receipt's `spec` column hashes: this file.
pub const DBG_SRC: &str = include_str!("cpu_dbg.rs");

/// The `dbg` claim at width `w`, to be run on [`dbg_cut`] of the CPU netlist.
pub fn dbg_claim(w: usize, spec: &DbgSpec) -> Claim<'_> {
    Claim::comb(&dbg_id(w), DBG_SRC, spec)
}
