//! # The step function: one definition of what an Ingot-4 instruction does
//!
//! ```text
//!   step :  (state, byte0, byte1, test)  ->  (next_state, consumed)
//! ```
//!
//! Everything here is written against [`hw_proof::BvDomain`] and nothing else, so the same
//! text is run as plain arithmetic on 64 states at once (`Concrete`) and as an AIG
//! (`Symbolic`). There is no second copy of any rule. See `ISA-ingot4-step-model.md` for the
//! contract; PF46 section numbers are cited at every rule.
//!
//! ## How the text is organised
//!
//! Every instruction is a *hit* (a 1-bit predicate on `byte0`, true for exactly its own
//! opcodes and only while the machine is running) plus an *effect* on a few fields. The
//! opcodes are mutually exclusive, so combining the effects is a priority-free chain of
//! multiplexers:
//!
//! ```text
//!   acc' = hold
//!   acc' = hit_ldm ? lo       : acc'
//!   acc' = hit_ld  ? R[lo]    : acc'          ...one line per instruction that writes acc
//! ```
//!
//! A field an instruction does not mention is not on its line, which is what "everything
//! else is unchanged" means in the spec. The register file, the stack and the PC get the
//! same treatment below.
//!
//! ## A worked example: `ADD R3` with `acc = 9`, `R3 = 8`, `cy = 1`
//!
//! ```text
//!   byte0 = 1000 0011   hi = 8 (ADD)   lo = 3
//!   sum   = 9 + 8 + 1 = 18 = 1 0010    -> acc' = 0010 = 2,  cy' = 1
//!   pc'   = pc + 1
//! ```
//!
//! ## The undefined opcodes
//!
//! A first byte that matches no hit leaves every field alone except `pc`, which advances by
//! one: a one-byte `NOP` (PF46 section 4.3 tier D, section 6.4). That is not a special case
//! in the text; it is what "no hit" means.

use crate::defect::Defect;
use crate::error::IsaError;
use crate::state::{field_widths, State, FIELD_NAMES, MAX_WIDTH, MIN_WIDTH, REGISTERS};
use hw_proof::BvDomain;

/// The result of one step.
#[derive(Clone, Debug)]
pub struct Step<V> {
    /// The state after the instruction.
    pub next: State<V>,
    /// How many ROM bytes the instruction used: 0 (halted), 1, or 2. Two bits.
    ///
    /// This is the clock count of the netlist (PF46 section 6.1: one clock per byte) and what
    /// the refinement's `done_k` is defined from (VER18 section 5.6).
    pub consumed: V,
    /// How many clocks the netlist spends on it: `max(consumed, 1)`, two bits. A halted machine
    /// consumes no ROM byte but still ticks one idle clock (VER18 section 12.4: `c = 1`).
    pub clocks: V,
    /// One bit: the instruction retires on clock 1 (`clocks != 2`), VER18 section 5.6's
    /// `done_1`.
    pub done_1: V,
}

/// The Ingot-4 ISA at one PC width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Isa {
    w: usize,
}

impl Isa {
    /// The model at PC width `w`, `8..=12` (8 = Tiny Tapeout, 12 = architectural, PF46
    /// section 5). Anything else is refused.
    pub fn new(w: usize) -> Result<Isa, IsaError> {
        if (MIN_WIDTH..=MAX_WIDTH).contains(&w) {
            Ok(Isa { w })
        } else {
            Err(IsaError::BadWidth { width: w })
        }
    }

    /// The PC width.
    pub fn width(&self) -> usize {
        self.w
    }

    /// One instruction. See the module documentation and `ISA-ingot4-step-model.md`.
    ///
    /// `byte0` is `ROM[pc]`, `byte1` is `ROM[pc + 1]` (used only by `JCN FIM JUN JMS`) and
    /// `test` is the `TEST` pin (1 bit), **as sampled at the clock that executes the
    /// instruction**: the clock that fetches the last byte, which is clock 2 of a two-byte
    /// instruction (the netlist reads `i_c.test` there). Only `JCN` reads it, and `JCN` is
    /// two bytes, so the pin's value at clock 1 of a `JCN` is irrelevant.
    pub fn step<D: BvDomain>(
        &self,
        d: &mut D,
        s: &State<D::V>,
        byte0: &D::V,
        byte1: &D::V,
        test: &D::V,
    ) -> Result<Step<D::V>, IsaError> {
        self.step_with(d, s, byte0, byte1, test, None)
    }

    /// [`Isa::step`] with one rule deliberately broken (see [`Defect`]); `None` is the
    /// healthy model.
    pub fn step_with<D: BvDomain>(
        &self,
        d: &mut D,
        s: &State<D::V>,
        byte0: &D::V,
        byte1: &D::V,
        test: &D::V,
        defect: Option<Defect>,
    ) -> Result<Step<D::V>, IsaError> {
        let w = self.w;
        s.check(d, w)?;
        for (what, v, expected) in [("byte0", byte0, 8), ("byte1", byte1, 8), ("test", test, 1)] {
            let got = d.width(v);
            if got != expected {
                return Err(IsaError::Shape {
                    what,
                    expected,
                    got,
                });
            }
        }
        let out = build(d, w, s, byte0, byte1, test, defect);
        match d.fault() {
            Some(f) => Err(IsaError::Domain(f.clone())),
            None => Ok(out),
        }
    }

    /// The ROM addresses the machine puts on its fetch port in the two clocks of the next
    /// instruction (VER18 section 5.6: `obs_1 = PC`, `obs_2 = PC + 1`):
    ///
    /// ```text
    ///   clock 1:  address = pc
    ///   clock 2:  address = (pc + 1) mod 2^W       (only a two-byte instruction has one)
    ///   halted:   the PC holds, so the address is pc on every clock
    /// ```
    ///
    /// It depends on the state alone, not on the bytes fetched, which is why a bit-blasted
    /// step needs no ROM to name them. Written over the domain like [`Isa::step`], so the
    /// whole-CPU miter can XOR the netlist's `rom_addr` against it.
    pub fn fetch_addresses<D: BvDomain>(
        &self,
        d: &mut D,
        s: &State<D::V>,
    ) -> Result<(D::V, D::V), IsaError> {
        s.check(d, self.w)?;
        let one = d.constant(self.w, 1);
        let next = d.add(&s.pc, &one);
        let second = d.mux(&s.halted, &s.pc, &next);
        match d.fault() {
            Some(f) => Err(IsaError::Domain(f.clone())),
            None => Ok((s.pc.clone(), second)),
        }
    }
}

// ---------------------------------------------------------------- small helpers --

/// `v == k` as a 1-bit value.
fn is<D: BvDomain>(d: &mut D, v: &D::V, k: u128) -> D::V {
    let width = d.width(v);
    let c = d.constant(width, k);
    d.eq(v, &c)
}

/// `a AND b` of two 1-bit values.
fn both<D: BvDomain>(d: &mut D, a: &D::V, b: &D::V) -> D::V {
    d.and(a, b)
}

/// `a AND NOT b` of two 1-bit values.
fn but_not<D: BvDomain>(d: &mut D, a: &D::V, b: &D::V) -> D::V {
    let nb = d.not(b);
    d.and(a, &nb)
}

/// Fold `(hit, value)` pairs over a default: the last hit wins, which is the only hit because
/// the opcodes are mutually exclusive.
fn chain<D: BvDomain>(d: &mut D, default: &D::V, cases: &[(D::V, D::V)]) -> D::V {
    let mut value = default.clone();
    for (hit, v) in cases {
        value = d.mux(hit, v, &value);
    }
    value
}

/// `a + b + cin` of two 4-bit values and a carry-in bit: the 4-bit sum and the carry out.
///
/// Done in 5 bits so that bit 4 *is* the carry:
///
/// ```text
///   a = 1001 (9)   b = 1000 (8)   cin = 1     0 1001
///                                           + 0 1000
///                                           + 0 0001
///                                           = 1 0010   -> sum 0010, carry 1
/// ```
fn add_carry<D: BvDomain>(d: &mut D, a: &D::V, b: &D::V, cin: &D::V) -> (D::V, D::V) {
    let z1 = d.constant(1, 0);
    let z4 = d.constant(4, 0);
    let a5 = d.concat(&z1, a);
    let b5 = d.concat(&z1, b);
    let c5 = d.concat(&z4, cin);
    let t = d.add(&a5, &b5);
    let sum = d.add(&t, &c5);
    (d.slice(&sum, 3, 0), d.bit(&sum, 4))
}

/// Read `regs[idx]` with a 4-level multiplexer tree on the bits of `idx` (`R[lo]` of the
/// netlist's register read port).
fn read_reg<D: BvDomain>(d: &mut D, regs: &[D::V], idx: &D::V) -> D::V {
    let mut layer: Vec<D::V> = regs.to_vec();
    for b in 0..4 {
        let sel = d.bit(idx, b);
        layer = layer
            .chunks(2)
            .map(|pair| d.mux(&sel, &pair[1], &pair[0]))
            .collect();
    }
    layer.swap_remove(0)
}

// ------------------------------------------------------------------------- build --

/// The whole step. Separate from [`Isa::step_with`] so that the checks and the fault read-out
/// stay out of the way of the semantics.
#[allow(clippy::too_many_arguments)]
fn build<D: BvDomain>(
    d: &mut D,
    w: usize,
    s: &State<D::V>,
    byte0: &D::V,
    byte1: &D::V,
    test: &D::V,
    defect: Option<Defect>,
) -> Step<D::V> {
    let has = |which: Defect| defect == Some(which);

    // --- the first byte -------------------------------------------------------------
    //   byte0 = [ hi | lo ]      hi = opcode row, lo = register / immediate / condition
    let hi = d.slice(byte0, 7, 4);
    let lo = d.slice(byte0, 3, 0);
    let lo0 = d.bit(&lo, 0);
    let run = d.not(&s.halted); // PF46d section 5: every effect is gated with `run`

    // --- decode: one 1-bit "this is opcode X" per defined instruction (PF46 4.2, 4.3) --
    let row = |d: &mut D, k: u128| is(d, &hi, k);
    let hlt = is(d, byte0, 0x01);
    let jcn = row(d, 0x1);
    let fim = {
        let r = row(d, 0x2);
        but_not(d, &r, &lo0) // even low nibble only: odd is SRC, undefined here
    };
    let jun = row(d, 0x4);
    let jms = row(d, 0x5);
    let add = row(d, 0x8);
    let sub = row(d, 0x9);
    let ld = row(d, 0xA);
    let xch = row(d, 0xB);
    let bbl = row(d, 0xC);
    let ldm = {
        let r = row(d, 0xD);
        if has(Defect::ERowActsAsLdm) {
            let e = row(d, 0xE);
            d.or(&r, &e)
        } else {
            r
        }
    };
    let f_row = row(d, 0xF);
    let f = |d: &mut D, k: u128| {
        let l = is(d, &lo, k);
        both(d, &f_row, &l)
    };
    let clb = f(d, 0x0);
    let clc = f(d, 0x1);
    let iac = f(d, 0x2);
    let cmc = f(d, 0x3);
    let cma = f(d, 0x4);
    let ral = f(d, 0x5);
    let rar = f(d, 0x6);
    let tcc = f(d, 0x7);
    let tcs = {
        let t = f(d, 0x9);
        if has(Defect::FbActsAsTcs) {
            let fb = f(d, 0xB);
            d.or(&t, &fb)
        } else {
            t
        }
    };

    // PF46 4.2 "Bytes": the two-byte instructions. byte1 is read only by these.
    let two = {
        let a = d.or(&jcn, &fim);
        let b = d.or(&jun, &jms);
        let t = d.or(&a, &b);
        if has(Defect::UndefinedIsTwoBytes) {
            let r7 = row(d, 0x7);
            d.or(&t, &r7)
        } else {
            t
        }
    };

    // --- values -----------------------------------------------------------------------
    let acc_zero = is(d, &s.acc, 0);
    let rn = read_reg(d, &s.regs, &lo); // Rn, the register named by the low nibble
    let rn_for_ld = if has(Defect::LdReadsRnPlus1) {
        let one4 = d.constant(4, 1);
        let next = d.add(&lo, &one4);
        read_reg(d, &s.regs, &next)
    } else {
        rn.clone()
    };
    let zero1 = d.constant(1, 0);
    let one1 = d.constant(1, 1);
    let zero4 = d.constant(4, 0);
    let zero3 = d.constant(3, 0);

    // ADD: acc + Rn + cy (PF46 4.2 row 4).
    let add_cin = if has(Defect::AddIgnoresCarry) {
        &zero1
    } else {
        &s.cy
    };
    let (add_sum, add_cy) = add_carry(d, &s.acc, &rn, add_cin);

    // SUB: acc + ~Rn + ~cy; cy = 1 means no borrow (PF46 4.2 row 5, 6.2).
    let not_rn = d.not(&rn);
    let not_cy = d.not(&s.cy);
    let sub_cin = if has(Defect::SubIgnoresBorrow) {
        &one1
    } else {
        &not_cy
    };
    let (sub_diff, sub_cy_true) = add_carry(d, &s.acc, &not_rn, sub_cin);
    let sub_cy = if has(Defect::SubCarryInverted) {
        d.not(&sub_cy_true)
    } else {
        sub_cy_true
    };

    // IAC: acc + 1, carry out when acc was 15 (PF46 4.2 row 6).
    let one4 = d.constant(4, 1);
    let iac_acc = d.add(&s.acc, &one4);
    let iac_cy = is(d, &s.acc, 15);

    // CMA: ~acc. RAL / RAR rotate {cy, acc} (PF46 4.3 A2).
    let cma_acc = if has(Defect::CmaNoop) {
        s.acc.clone()
    } else {
        d.not(&s.acc)
    };
    let acc_lo3 = d.slice(&s.acc, 2, 0);
    let acc_hi3 = d.slice(&s.acc, 3, 1);
    let acc3 = d.bit(&s.acc, 3);
    let acc0 = d.bit(&s.acc, 0);
    //   RAL:  cy <- acc[3];  acc <- {acc[2:0], cy}
    //   RAR:  cy <- acc[0];  acc <- {cy, acc[3:1]}
    let ral_in = if has(Defect::RalIgnoresCarry) {
        &zero1
    } else {
        &s.cy
    };
    let ral_acc = d.concat(&acc_lo3, ral_in);
    let rar_in = if has(Defect::RarIgnoresCarry) {
        &zero1
    } else {
        &s.cy
    };
    let rar_acc = d.concat(rar_in, &acc_hi3);

    // TCC: acc <- cy.  TCS: acc <- 9 + cy (PF46 4.2 rows 17 and 8).
    let tcc_acc = d.concat(&zero3, &s.cy);
    let nine = d.constant(4, 9);
    let tcs_acc = if has(Defect::TcsAlways9) {
        nine
    } else {
        d.add(&nine, &tcc_acc)
    };

    // --- gated hits: an instruction takes effect only while running --------------------
    let g = |d: &mut D, h: &D::V| both(d, &run, h);
    let h_hlt = g(d, &hlt);
    let h_ldm = g(d, &ldm);
    let h_ld = g(d, &ld);
    let h_xch = g(d, &xch);
    let h_add = g(d, &add);
    let h_sub = g(d, &sub);
    let h_bbl = g(d, &bbl);
    let h_iac = g(d, &iac);
    let h_clb = g(d, &clb);
    let h_clc = g(d, &clc);
    let h_cmc = g(d, &cmc);
    let h_cma = if has(Defect::HaltedNotGated) {
        cma.clone() // the broken rule: no `run` gate
    } else {
        g(d, &cma)
    };
    let h_ral = g(d, &ral);
    let h_rar = g(d, &rar);
    let h_tcc = g(d, &tcc);
    let h_tcs = g(d, &tcs);
    let h_fim = g(d, &fim);
    let h_jms = g(d, &jms);

    // --- ACC (PF46 4.2) -------------------------------------------------------------------
    let bbl_acc = if has(Defect::BblKeepsAcc) {
        s.acc.clone()
    } else {
        lo.clone()
    };
    let ldm_acc = if has(Defect::LdmHighNibble) {
        hi.clone()
    } else {
        lo.clone()
    };
    let acc_next = chain(
        d,
        &s.acc,
        &[
            (h_ldm.clone(), ldm_acc),
            (h_ld.clone(), rn_for_ld),
            (h_xch.clone(), rn.clone()),
            (h_add.clone(), add_sum),
            (h_sub.clone(), sub_diff),
            (h_bbl.clone(), bbl_acc),
            (h_iac.clone(), iac_acc),
            (h_clb.clone(), zero4.clone()),
            (h_cma, cma_acc),
            (h_ral.clone(), ral_acc),
            (h_rar.clone(), rar_acc),
            (h_tcc.clone(), tcc_acc),
            (h_tcs.clone(), tcs_acc),
        ],
    );

    // --- CY (PF46 4.2) --------------------------------------------------------------------
    let iac_cy_next = if has(Defect::IacNoCarry) {
        s.cy.clone()
    } else {
        iac_cy
    };
    let not_cy_cmc = if has(Defect::CmcNoop) {
        s.cy.clone()
    } else {
        not_cy
    };
    let mut cy_cases = vec![
        (h_add, add_cy),
        (h_sub, sub_cy),
        (h_iac, iac_cy_next),
        (h_cmc, not_cy_cmc),
        (h_ral, acc3),
        (h_rar, acc0),
        (h_tcs, zero1.clone()),
    ];
    if !has(Defect::ClbKeepsCarry) {
        cy_cases.push((h_clb, zero1.clone()));
    }
    if !has(Defect::ClcNoop) {
        cy_cases.push((h_clc, zero1.clone()));
    }
    if !has(Defect::TccKeepsCarry) {
        cy_cases.push((h_tcc, zero1.clone()));
    }
    let cy_next = chain(d, &s.cy, &cy_cases);

    // --- the register file (PF46 4.2 rows 3 and 9) -------------------------------------------
    //   XCH Rn : Rn <- acc (the old acc; the new acc is Rn, above)
    //   FIM Pp : R[2p] <- byte1[7:4],  R[2p+1] <- byte1[3:0]
    let pair = d.slice(&lo, 3, 1);
    let b1_hi = d.slice(byte1, 7, 4);
    let b1_lo = d.slice(byte1, 3, 0);
    let (fim_even, fim_odd) = if has(Defect::FimSwapsNibbles) {
        (b1_lo.clone(), b1_hi.clone())
    } else {
        (b1_hi, b1_lo)
    };
    let mut regs_next = Vec::with_capacity(REGISTERS);
    for (i, old) in s.regs.iter().enumerate() {
        let mut v = old.clone();
        if !has(Defect::XchNoWriteBack) {
            let here = is(d, &lo, i as u128);
            let we = both(d, &h_xch, &here);
            v = d.mux(&we, &s.acc, &v);
        }
        let this_pair = is(d, &pair, (i / 2) as u128);
        let we = both(d, &h_fim, &this_pair);
        let data = if i % 2 == 0 { &fim_even } else { &fim_odd };
        v = d.mux(&we, data, &v);
        regs_next.push(v);
    }

    // --- the stack (PF46 section 5 and 6.4) ---------------------------------------------------
    //   sp is the NEXT-WRITE slot (the oracles' numbering).  sp = 3 indexes like 2 (as built).
    //   push v : stack[sp] <- v ; sp <- (sp + 1) mod 3        (JMS)
    //   pop    : sp <- (sp - 1) mod 3 ; top = stack[sp]       (BBL)
    let two2 = d.constant(2, 2);
    let one2 = d.constant(2, 1);
    let zero2 = d.constant(2, 0);
    let sp_is3 = is(d, &s.sp, 3);
    let p2 = d.mux(&sp_is3, &two2, &s.sp); // sp clamped to 0..=2
    let p2_is0 = is(d, &p2, 0);
    let p2_is2 = is(d, &p2, 2);
    // top = stack[(p2 - 1) mod 3]
    let p2_m1 = d.sub(&p2, &one2);
    let top_idx = if has(Defect::BblPopsNextWriteSlot) {
        p2.clone()
    } else {
        d.mux(&p2_is0, &two2, &p2_m1)
    };
    let top = {
        let t0 = d.bit(&top_idx, 0);
        let t1 = d.bit(&top_idx, 1);
        let low = d.mux(&t0, &s.stack[1], &s.stack[0]);
        d.mux(&t1, &s.stack[2], &low)
    };
    let p2_p1 = d.add(&p2, &one2);
    let sp_after_push = if has(Defect::PushNoWrap) {
        p2_p1
    } else {
        d.mux(&p2_is2, &zero2, &p2_p1)
    };
    // pop: sp <- sp - 1, but 0 wraps to 2 (and 3 -> 2, which is 3 - 1)
    let sp_is0 = is(d, &s.sp, 0);
    let sp_m1 = d.sub(&s.sp, &one2);
    let sp_after_pop = d.mux(&sp_is0, &two2, &sp_m1);

    // --- the PC (PF46 sections 4.2, 5, 6.1) ----------------------------------------------------
    let c1 = d.constant(w, 1);
    let c2 = d.constant(w, 2);
    let pc1 = d.add(&s.pc, &c1);
    let pc2 = d.add(&s.pc, &c2);
    // The default: fall through by the instruction's length.
    let fall = d.mux(&two, &pc2, &pc1);
    let fall = if has(Defect::HltFreezesPc) {
        d.mux(&hlt, &s.pc, &fall)
    } else {
        fall
    };

    // JUN / JMS: the 12-bit address {byte0[3:0], byte1}, its top bits dropped above W
    // (PF46 4.2 rows 11, 12; PF46d D6).
    let target12 = if has(Defect::JumpDropsHighNibble) {
        let z = d.constant(4, 0);
        d.concat(&z, byte1)
    } else {
        d.concat(&lo, byte1)
    };
    let jump_target = if w == 12 {
        target12
    } else {
        d.slice(&target12, w - 1, 0)
    };

    // JCN (PF46 4.2 row 10 and truth table): the tests selected by c2 c1 c0 are ORed, then
    // inverted when c3 is set; the page is the page of the NEXT instruction, pc2[W-1:8].
    let (c0, c1b, c2b, c3) = (d.bit(&lo, 0), d.bit(&lo, 1), d.bit(&lo, 2), d.bit(&lo, 3));
    let by_zero = both(d, &c2b, &acc_zero);
    let by_cy = if has(Defect::JcnIgnoresCarry) {
        zero1.clone()
    } else {
        both(d, &c1b, &s.cy)
    };
    let by_pin = both(d, &c0, test);
    let any = {
        let a = d.or(&by_zero, &by_cy);
        d.or(&a, &by_pin)
    };
    let inverted = d.not(&any);
    let taken = if has(Defect::JcnIgnoresInvert) {
        any
    } else {
        d.mux(&c3, &inverted, &any)
    };
    let page_from = if has(Defect::JcnPageOfCurrent) {
        &s.pc
    } else {
        &pc2
    };
    let jcn_target = if w > 8 {
        let page = d.slice(page_from, w - 1, 8);
        d.concat(&page, byte1)
    } else {
        byte1.clone() // W = 8: no page field, every JCN target is in-page by construction
    };
    let jcn_taken = both(d, &jcn, &taken);

    let pc_run = chain(
        d,
        &fall,
        &[
            (jcn_taken, jcn_target),
            (jun.clone(), jump_target.clone()),
            (jms.clone(), jump_target),
            (bbl.clone(), top.clone()),
        ],
    );
    // Halted: the PC holds (PF46d section 5).
    let pc_next = d.mux(&s.halted, &s.pc, &pc_run);

    // --- the stack, written (JMS pushes pc2, the address after the operand byte) --------------
    let push_value = if has(Defect::JmsPushesPc1) {
        &pc1
    } else {
        &pc2
    };
    let mut stack_next = Vec::with_capacity(3);
    for (i, old) in s.stack.iter().enumerate() {
        let here = is(d, &p2, i as u128);
        let we = both(d, &h_jms, &here);
        stack_next.push(d.mux(&we, push_value, old));
    }
    let sp_next = chain(d, &s.sp, &[(h_jms, sp_after_push), (h_bbl, sp_after_pop)]);

    // --- HALTED, and how many bytes were used -------------------------------------------------
    let halted_next = d.or(&s.halted, &h_hlt);
    let len2 = d.constant(2, 2);
    let len1 = d.constant(2, 1);
    let len = d.mux(&two, &len2, &len1);
    let consumed = d.mux(&s.halted, &zero2, &len);
    // The netlist ticks one idle clock when halted (VER18 section 12.4: `c = 1`), so the clock
    // count is `max(consumed, 1)`; `done_1` says the instruction retires on clock 1.
    let clocks = d.mux(&s.halted, &len1, &len);
    let done_1 = {
        let is_two = is(d, &clocks, 2);
        d.not(&is_two)
    };

    Step {
        next: State {
            pc: pc_next,
            acc: acc_next,
            cy: cy_next,
            regs: regs_next,
            stack: stack_next,
            sp: sp_next,
            halted: halted_next,
        },
        consumed,
        clocks,
        done_1,
    }
}

/// The widths of the step's 24 output fields at PC width `w` plus `consumed` (2 bits), for
/// callers that flatten an output (the bit-blaster does).
pub fn output_widths(w: usize) -> Vec<usize> {
    let mut v = field_widths(w).to_vec();
    v.extend([2, 2, 1]);
    v
}

/// Names of the outputs, parallel to [`output_widths`].
pub fn output_names() -> Vec<&'static str> {
    let mut v = FIELD_NAMES.to_vec();
    v.extend(["consumed", "clocks", "done_1"]);
    v
}
