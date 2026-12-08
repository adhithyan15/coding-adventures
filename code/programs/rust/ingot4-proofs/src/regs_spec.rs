//! # The Ingot-4 register file, one clock (a `step-equiv` specification)
//!
//! Sources: PF46 section 5 (`R0..R15`, 16 x 4 bits, pairs `P0..P7 = (R0,R1) ... (R14,R15)`,
//! reset sets `R0..R15 = 0`), PF46 section 6 (`LD`, `ADD`, `SUB`, `XCH`, `INC` read the register
//! the opcode names; `XCH Rn` writes `ACC` into `Rn`; `FIM Pp, D` writes `R(2p)` and `R(2p+1)`
//! in one clock through two independent write ports) and PF46d section 4 (the caller chooses
//! which address and data feed each port). Two facts are **not** in PF46 and come only from the
//! headers of `ingot4-netlist/src/regs.rs` and `hnl-builder/src/datapath/seq.rs`: when both write
//! ports hit the same register in one clock the higher-numbered port (1) wins, and the block
//! itself is plain storage (no `INC`, no pair logic: those are the caller's wiring). So for the
//! same-register rule this file is not an independent source.
//!
//! ```text
//!   q_eff = rst ? 0 : q                          (async reset, VER18 3.5)
//!   rdata0 = R[raddr0]                           (reads q_eff)
//!   R[r]'  = port 1 hits r ? wdata1 : port 0 hits r ? wdata0 : R[r]      port p hits r = we_p & waddr_p == r
//!   next state = rst ? 0 : R'
//! ```
//!
//! ## Flop order
//!
//! HNLF sorts flops by instance name as bytes. Bit `b` of register `r` is `r{r}_q_{b}`, so the
//! registers are in the order `R0 R10 R11 ... R15 R1 R2 ... R9` (`r10_q` sorts before `r1_q`:
//! the character `0` is below `_`). [`RegsLayout`] sorts the names; `tests/mem.rs` checks it
//! against the netlist's symbol table.
//!
//! Ports, in order. Inputs: `clk` (not a variable), `rst`, `we0`, `waddr0[A]`, `wdata0[W]`,
//! `we1`, `waddr1[A]`, `wdata1[W]`, `raddr0[A]`. Output: `rdata0[W]`. State: `2^A * W` flops.
//!
//! The specification is generic in the register count and width: it is checked against a native
//! form by enumeration at a scaled size (4 x 1, 15 bits) and written once for the real 16 x 4
//! (87 bits: a SAT miter only; see the README for the rung each row gets).

use hw_proof::{BvDomain, NativeIo, NativeOut, Spec, SpecIo, SpecOut};

/// The state in flop order: `owner[k] = (register, bit)` of flop `k`.
#[derive(Clone, Debug)]
pub struct RegsLayout {
    /// What each flop holds, in flop order.
    pub owner: Vec<(usize, usize)>,
}

impl RegsLayout {
    /// The layout of `regs` registers of `width` bits: the flops sorted by instance name.
    pub fn new(regs: usize, width: usize) -> RegsLayout {
        let mut named: Vec<(String, (usize, usize))> = Vec::new();
        for r in 0..regs {
            for b in 0..width {
                named.push((format!("r{r}_q_{b}"), (r, b)));
            }
        }
        named.sort_by(|a, b| a.0.cmp(&b.0));
        RegsLayout {
            owner: named.into_iter().map(|(_, f)| f).collect(),
        }
    }

    /// The instance names in flop order.
    pub fn names(&self) -> Vec<String> {
        self.owner
            .iter()
            .map(|(r, b)| format!("r{r}_q_{b}"))
            .collect()
    }
}

/// The register-file specification.
#[derive(Clone, Copy, Debug)]
pub struct RegsSpec {
    /// The number of registers, a power of two from 2 to 16.
    pub regs: usize,
    /// The register width, 1 to 4.
    pub width: usize,
    /// Only a test sets this: port 0 wins a same-register conflict (wrong).
    pub port0_wins: bool,
}

impl RegsSpec {
    /// The correct specification for `regs` registers of `width` bits.
    ///
    /// # Panics
    /// If `regs` is not 2, 4, 8 or 16, or `width` is not in 1 to 4.
    pub fn new(regs: usize, width: usize) -> RegsSpec {
        check_shape(regs, width);
        RegsSpec {
            regs,
            width,
            port0_wins: false,
        }
    }

    /// The address width.
    pub fn addr_bits(&self) -> usize {
        self.regs.trailing_zeros() as usize
    }
}

fn check_shape(regs: usize, width: usize) {
    assert!(
        [2, 4, 8, 16].contains(&regs) && (1..=4).contains(&width),
        "register file {regs} x {width} is outside 2/4/8/16 x 1..=4"
    );
}

impl Spec for RegsSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
        check_shape(self.regs, self.width);
        let lay = RegsLayout::new(self.regs, self.width);
        let n = lay.owner.len();
        let a = self.addr_bits();
        let (rst, we0, waddr0, wdata0) =
            (&io.inputs[1], &io.inputs[2], &io.inputs[3], &io.inputs[4]);
        let (we1, waddr1, wdata1, raddr) =
            (&io.inputs[5], &io.inputs[6], &io.inputs[7], &io.inputs[8]);
        let zero_state = d.constant(n, 0);
        let q = d.mux(rst, &zero_state, &io.state);
        // Register r, read out of the flops.
        let reg_of = |d: &mut D, r: usize| -> D::V {
            let pos: Vec<usize> = (0..self.width)
                .map(|b| lay.owner.iter().position(|&f| f == (r, b)).unwrap_or(0))
                .collect();
            let mut v = d.bit(&q, pos[0]);
            for &p in &pos[1..] {
                let bit = d.bit(&q, p);
                v = d.concat(&bit, &v);
            }
            v
        };
        let zero_w = d.constant(self.width, 0);
        let mut read = zero_w.clone();
        let mut after: Vec<D::V> = Vec::with_capacity(self.regs);
        for r in 0..self.regs {
            let cur = reg_of(d, r);
            let at = d.constant(a, r as u128);
            // Read: an AND-OR over the registers, the select being an address compare.
            let sel = d.eq(raddr, &at);
            let pick = d.mux(&sel, &cur, &zero_w);
            read = d.or(&read, &pick);
            // Write: the ports apply in turn, the later one overriding the earlier.
            let hit0 = {
                let m = d.eq(waddr0, &at);
                d.and(we0, &m)
            };
            let hit1 = {
                let m = d.eq(waddr1, &at);
                d.and(we1, &m)
            };
            // The ports in order of application, the last one winning; the knob picks the order.
            let hits = [&hit0, &hit1];
            let datas = [wdata0, wdata1];
            let [first, second] = [[0, 1], [1, 0]][usize::from(self.port0_wins)];
            let t = d.mux(hits[first], datas[first], &cur);
            let v = d.mux(hits[second], datas[second], &t);
            after.push(v);
        }
        let bits: Vec<D::V> = lay
            .owner
            .iter()
            .map(|&(r, b)| d.bit(&after[r], b))
            .collect();
        let mut next = bits[0].clone();
        for b in &bits[1..] {
            next = d.concat(b, &next);
        }
        let next = d.mux(rst, &zero_state, &next);
        SpecOut {
            outputs: vec![read],
            next: Some(next),
        }
    }
}

/// The native-integer form (state at most 64 bits).
pub fn regs_native(spec: RegsSpec) -> impl Fn(&NativeIo) -> NativeOut {
    check_shape(spec.regs, spec.width);
    let lay = RegsLayout::new(spec.regs, spec.width);
    let wmask = (1u64 << spec.width) - 1;
    let amask = (spec.regs as u64) - 1;
    move |io| {
        let rst = io.inputs[1] & 1;
        let q = if rst == 1 { 0 } else { io.state };
        let mut r = vec![0u64; spec.regs];
        for (k, &(reg, bit)) in lay.owner.iter().enumerate() {
            r[reg] |= ((q >> k) & 1) << bit;
        }
        let rdata = r[(io.inputs[8] & amask) as usize];
        let ports = [
            (io.inputs[2] & 1, io.inputs[3] & amask, io.inputs[4] & wmask),
            (io.inputs[5] & 1, io.inputs[6] & amask, io.inputs[7] & wmask),
        ];
        let order: [usize; 2] = [[0, 1], [1, 0]][usize::from(spec.port0_wins)];
        let mut after = r.clone();
        for p in order {
            let (we, addr, data) = ports[p];
            if we == 1 {
                after[addr as usize] = data;
            }
        }
        let mut next = 0u64;
        for (k, &(reg, bit)) in lay.owner.iter().enumerate() {
            next |= ((after[reg] >> bit) & 1) << k;
        }
        NativeOut {
            outputs: vec![rdata],
            next: if rst == 1 { 0 } else { next },
        }
    }
}
