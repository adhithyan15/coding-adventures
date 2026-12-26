//! # The step function: one definition of what an Ingot-4X instruction does
//!
//! ```text
//!   step : (state, byte0, byte1, fin_byte, rdata, test, core_en) -> (state', io)
//! ```
//!
//! Everything is written against [`hw_proof::BvDomain`] and nothing else, so the same text is
//! run as plain arithmetic on 64 states at once (`Concrete`) and as an AIG (`Symbolic`).
//! There is no second copy of any rule. Section numbers are those of
//! `ISA-ingot4x-step-model.md`.
//!
//! ## How the text is organised
//!
//! Every instruction is a *hit* (a 1-bit predicate on `byte0`) gated by `run`
//! (`core_en AND NOT halted`), plus an *effect* on a few fields. The hits are mutually
//! exclusive, so the effects combine as a chain of multiplexers:
//!
//! ```text
//!   acc' = hold
//!   acc' = hit_ldm ? lo    : acc'
//!   acc' = hit_ld  ? R[lo] : acc'          ...one line per instruction that writes acc
//! ```
//!
//! A field an instruction does not mention is not on its line, which is what "everything else
//! is unchanged" means. With `byte0` a constant, every hit is a constant and the AIG folds
//! away every input the instruction does not read; the independence tests rely on that.
//!
//! ## `io` never depends on `rdata`
//!
//! `io` is built from `byte0` and the state *before* the instruction only (ING04 section 5.2
//! rule 2), so the system model can compute it first, fetch `rdata`, and then the next state.
//!
//! ## A worked example: `SBM` with `acc = 3`, memory `M = 5`, `cy = 0`
//!
//! ```text
//!   SBM:  {cy, acc} <- acc + ~M + ~cy  =  3 + 10 + 1 = 14 = 0 1110
//!                                       acc' = 14, cy' = 0 (a borrow happened)
//! ```

use crate::defect::Defect;
use crate::error::IsaError;
use crate::state::{field_widths, State, FIELD_NAMES, MAX_WIDTH, MIN_WIDTH, REGISTERS};
use hw_proof::BvDomain;

/// The kind of step that was taken (spec section 3.3). It is a report, not state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    /// A defined instruction ran.
    Executed,
    /// `byte0` is undefined: executed as a one-byte `NOP`.
    UndefinedAsNop,
    /// `HLT` with `hlt_enable = false`: executed as a `NOP`.
    HltDisabled,
    /// The machine is halted.
    Halted,
    /// `core_en = 0`.
    Disabled,
}

impl Tag {
    /// The 3-bit code.
    pub fn code(self) -> u8 {
        match self {
            Tag::Executed => 0,
            Tag::UndefinedAsNop => 1,
            Tag::HltDisabled => 2,
            Tag::Halted => 3,
            Tag::Disabled => 4,
        }
    }

    /// The tag with this code.
    pub fn from_code(code: u64) -> Option<Tag> {
        [
            Tag::Executed,
            Tag::UndefinedAsNop,
            Tag::HltDisabled,
            Tag::Halted,
            Tag::Disabled,
        ]
        .into_iter()
        .find(|t| u64::from(t.code()) == code)
    }
}

/// The `cbus4` request (spec section 3.1).
#[derive(Clone, Debug)]
pub struct Io<V> {
    /// An instruction executes in this step. 1 bit.
    pub exec: V,
    /// `SRC`. 1 bit.
    pub src_strobe: V,
    /// The `SRC` address `R[2p]:R[2p+1]`, or 0. 8 bits.
    pub src: V,
    /// ROM-port command line (`WRR`, `RDR`). 1 bit.
    pub cm_rom: V,
    /// RAM command lines, `decode(dcl)` or 0. 4 bits.
    pub cm_ram: V,
    /// Operation code, or 0. 4 bits.
    pub opa: V,
    /// Write data (the old `acc`), or 0. 4 bits.
    pub wdata: V,
}

impl<V> Io<V> {
    /// The 7 fields in the order of the struct.
    pub fn fields(&self) -> [&V; 7] {
        [
            &self.exec,
            &self.src_strobe,
            &self.src,
            &self.cm_rom,
            &self.cm_ram,
            &self.opa,
            &self.wdata,
        ]
    }
}

/// The result of one step.
#[derive(Clone, Debug)]
pub struct Step<V> {
    /// The state after the instruction.
    pub next: State<V>,
    /// The `cbus4` request.
    pub io: Io<V>,
    /// ROM bytes the PC steps over: 0, 1 or 2. 2 bits.
    pub consumed: V,
    /// Netlist clocks: 1 or 2. 2 bits. (`FIN` is 2 clocks for 1 byte.)
    pub clocks: V,
    /// 1 bit: the instruction retires on clock 1 (`clocks != 2`).
    pub done_1: V,
    /// Which kind of step this was. 3 bits, see [`Tag`].
    pub tag: V,
}

/// Widths of the step's outputs at PC width `w`: the 25 state fields, the 7 `io` fields, then
/// `consumed`, `clocks`, `done_1`, `tag`.
pub fn output_widths(w: usize) -> Vec<usize> {
    let mut v = field_widths(w).to_vec();
    v.extend([1, 1, 8, 1, 4, 4, 4, 2, 2, 1, 3]);
    v
}

/// Names of the outputs, parallel to [`output_widths`].
pub fn output_names() -> Vec<&'static str> {
    let mut v = FIELD_NAMES.to_vec();
    v.extend([
        "exec",
        "src_strobe",
        "src",
        "cm_rom",
        "cm_ram",
        "opa",
        "wdata",
        "consumed",
        "clocks",
        "done_1",
        "tag",
    ]);
    v
}

/// The Ingot-4X ISA at one PC width.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Isa {
    w: usize,
    hlt_enable: bool,
}

impl Isa {
    /// The model at PC width `w`, `8..=12` (12 = architectural, 8 = window profile), with
    /// `hlt_enable` true. Anything else is refused.
    pub fn new(w: usize) -> Result<Isa, IsaError> {
        if (MIN_WIDTH..=MAX_WIDTH).contains(&w) {
            Ok(Isa {
                w,
                hlt_enable: true,
            })
        } else {
            Err(IsaError::BadWidth { width: w })
        }
    }

    /// The same model with the `hlt_enable` parameter set (spec section 2): when false,
    /// `0x01` is a tagged `NOP`.
    pub fn with_hlt_enable(self, hlt_enable: bool) -> Isa {
        Isa { hlt_enable, ..self }
    }

    /// The PC width.
    pub fn width(&self) -> usize {
        self.w
    }

    /// Whether `0x01` halts.
    pub fn hlt_enable(&self) -> bool {
        self.hlt_enable
    }

    /// One instruction.
    ///
    /// `byte0` is `ROM[pc]`; `byte1` is `ROM[(pc+1) mod 2^W]` (read by `JCN FIM JUN JMS
    /// ISZ`); `fin_byte` is the byte at the `FIN` address (see [`Isa::fetch_addresses`]);
    /// `rdata` is the `cbus4` read data (read by `SBM RDM RDR ADM RD0..RD3`); `test` is the
    /// **pin level** of `TEST` (`JCN` bit 0 is true when the pin is 0; see
    /// [`crate::TEST_PIN_NOT_ASSERTED`]); `core_en` is its value on clock 1.
    #[allow(clippy::too_many_arguments)]
    pub fn step<D: BvDomain>(
        &self,
        d: &mut D,
        s: &State<D::V>,
        byte0: &D::V,
        byte1: &D::V,
        fin_byte: &D::V,
        rdata: &D::V,
        test: &D::V,
        core_en: &D::V,
    ) -> Result<Step<D::V>, IsaError> {
        self.step_with(d, s, byte0, byte1, fin_byte, rdata, test, core_en, None)
    }

    /// [`Isa::step`] with one rule deliberately broken (see [`Defect`]); `None` is the
    /// healthy model. Environment-only defects have no effect here.
    #[allow(clippy::too_many_arguments)]
    pub fn step_with<D: BvDomain>(
        &self,
        d: &mut D,
        s: &State<D::V>,
        byte0: &D::V,
        byte1: &D::V,
        fin_byte: &D::V,
        rdata: &D::V,
        test: &D::V,
        core_en: &D::V,
        defect: Option<Defect>,
    ) -> Result<Step<D::V>, IsaError> {
        s.check(d, self.w)?;
        check_inputs(
            d,
            &[
                ("byte0", byte0, 8),
                ("byte1", byte1, 8),
                ("fin_byte", fin_byte, 8),
                ("rdata", rdata, 4),
                ("test", test, 1),
                ("core_en", core_en, 1),
            ],
        )?;
        let inputs = Inputs {
            byte0,
            byte1,
            fin_byte,
            rdata,
            test,
            core_en,
        };
        let out = build(d, *self, s, &inputs, defect);
        match d.fault() {
            Some(f) => Err(IsaError::Domain(f.clone())),
            None => Ok(out),
        }
    }

    /// The ROM addresses of the two fetches of the next instruction (spec section 6.3):
    ///
    /// ```text
    ///   obs_1 = pc
    ///   obs_2 = halted or not core_en  ->  pc
    ///           byte0 is FIN           ->  {page(pc+1), R0, R1}
    ///           otherwise              ->  (pc+1) mod 2^W
    /// ```
    ///
    /// `obs_2` depends on `byte0` and never on `rdata`.
    pub fn fetch_addresses<D: BvDomain>(
        &self,
        d: &mut D,
        s: &State<D::V>,
        byte0: &D::V,
        core_en: &D::V,
    ) -> Result<(D::V, D::V), IsaError> {
        self.fetch_addresses_with(d, s, byte0, core_en, None)
    }

    /// [`Isa::fetch_addresses`] with one rule broken (only `PageFromOwnAddress` matters).
    pub fn fetch_addresses_with<D: BvDomain>(
        &self,
        d: &mut D,
        s: &State<D::V>,
        byte0: &D::V,
        core_en: &D::V,
        defect: Option<Defect>,
    ) -> Result<(D::V, D::V), IsaError> {
        s.check(d, self.w)?;
        check_inputs(d, &[("byte0", byte0, 8), ("core_en", core_en, 1)])?;
        let one = d.constant(self.w, 1);
        let pc1 = d.add(&s.pc, &one);
        let not_halted = d.not(&s.halted);
        let run = d.and(core_en, &not_halted);
        // FIN is 0x3 followed by an even low nibble.
        let hi = d.slice(byte0, 7, 4);
        let row3 = is(d, &hi, 3);
        let bit0 = d.bit(byte0, 0);
        let fin = but_not(d, &row3, &bit0);
        let page_of = if defect == Some(Defect::PageFromOwnAddress) {
            &s.pc
        } else {
            &pc1
        };
        let pair0 = d.concat(&s.regs[0], &s.regs[1]);
        let fin_address = in_page(d, self.w, page_of, &pair0);
        let second = d.mux(&fin, &fin_address, &pc1);
        let second = d.mux(&run, &second, &s.pc);
        match d.fault() {
            Some(f) => Err(IsaError::Domain(f.clone())),
            None => Ok((s.pc.clone(), second)),
        }
    }
}

/// Refuse an input of the wrong width.
fn check_inputs<D: BvDomain>(
    d: &D,
    inputs: &[(&'static str, &D::V, usize)],
) -> Result<(), IsaError> {
    for &(what, v, expected) in inputs {
        let got = d.width(v);
        if got != expected {
            return Err(IsaError::Shape {
                what,
                expected,
                got,
            });
        }
    }
    Ok(())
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

/// `a OR b OR ...` of 1-bit values (at least one).
fn any_of<D: BvDomain>(d: &mut D, list: &[&D::V]) -> D::V {
    let mut out = list[0].clone();
    for v in &list[1..] {
        out = d.or(&out, v);
    }
    out
}

/// Fold `(hit, value)` pairs over a default: at most one hit is true.
fn chain<D: BvDomain>(d: &mut D, default: &D::V, cases: &[(D::V, D::V)]) -> D::V {
    let mut value = default.clone();
    for (hit, v) in cases {
        value = d.mux(hit, v, &value);
    }
    value
}

/// `{page(a), low}`: the page field of `a` above the 8-bit `low` byte. At `W = 8` the page is
/// empty and the answer is `low` (spec section 6).
fn in_page<D: BvDomain>(d: &mut D, w: usize, a: &D::V, low: &D::V) -> D::V {
    if w > 8 {
        let page = d.slice(a, w - 1, 8);
        d.concat(&page, low)
    } else {
        low.clone()
    }
}

/// `a + b + cin` of two 4-bit values and a carry-in: the 4-bit sum and the carry out, done in
/// 5 bits so that bit 4 is the carry.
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

/// Read `regs[idx]` with a 4-level multiplexer tree on the bits of `idx`.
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

/// The input values of one step.
struct Inputs<'a, V> {
    byte0: &'a V,
    byte1: &'a V,
    fin_byte: &'a V,
    rdata: &'a V,
    test: &'a V,
    core_en: &'a V,
}

// ------------------------------------------------------------------------- build --

/// The whole step. Separate from [`Isa::step_with`] so that the checks and the fault read-out
/// stay out of the way of the semantics.
fn build<D: BvDomain>(
    d: &mut D,
    isa: Isa,
    s: &State<D::V>,
    input: &Inputs<'_, D::V>,
    defect: Option<Defect>,
) -> Step<D::V> {
    let w = isa.w;
    let has = |which: Defect| defect == Some(which);
    let (byte0, byte1, fin_byte) = (input.byte0, input.byte1, input.fin_byte);
    let rdata = input.rdata;

    //   byte0 = [ hi | lo ]     hi = opcode row, lo = register / immediate / condition
    let hi = d.slice(byte0, 7, 4);
    let lo = d.slice(byte0, 3, 0);
    let lo0 = d.bit(&lo, 0);
    let zero1 = d.constant(1, 0);
    let zero4 = d.constant(4, 0);
    let zero8 = d.constant(8, 0);

    // --- run: every effect is gated with `core_en AND NOT halted` (spec 7.2) -----------
    let not_halted = d.not(&s.halted);
    let run = d.and(input.core_en, &not_halted);

    // --- decode (spec 5 and 7.1) ----------------------------------------------------
    let row = |d: &mut D, k: u128| is(d, &hi, k);
    let low = |d: &mut D, k: u128| is(d, &lo, k);
    let r0 = row(d, 0x0);
    let is_nop = is(d, byte0, 0x00);
    let is_hlt = is(d, byte0, 0x01);
    let jcn = row(d, 0x1);
    let r2 = row(d, 0x2);
    let fim = but_not(d, &r2, &lo0);
    let src = both(d, &r2, &lo0);
    let r3 = row(d, 0x3);
    let fin = but_not(d, &r3, &lo0);
    let jin = both(d, &r3, &lo0);
    let jun = row(d, 0x4);
    let jms = row(d, 0x5);
    let inc = row(d, 0x6);
    let isz = row(d, 0x7);
    let add = row(d, 0x8);
    let sub = row(d, 0x9);
    let ld = row(d, 0xA);
    let xch = row(d, 0xB);
    let bbl = row(d, 0xC);
    let ldm = row(d, 0xD);
    let e_row = row(d, 0xE);
    let f_row = row(d, 0xF);
    let e = |d: &mut D, k: u128| {
        let l = low(d, k);
        both(d, &e_row, &l)
    };
    let f = |d: &mut D, k: u128| {
        let l = low(d, k);
        both(d, &f_row, &l)
    };
    let (wrm, wmp, wrr, _wpm) = (e(d, 0), e(d, 1), e(d, 2), e(d, 3));
    let (wr0, wr1, wr2, wr3) = (e(d, 4), e(d, 5), e(d, 6), e(d, 7));
    let (sbm, rdm, rdr, adm) = (e(d, 8), e(d, 9), e(d, 0xA), e(d, 0xB));
    let (rd0, rd1, rd2, rd3) = (e(d, 0xC), e(d, 0xD), e(d, 0xE), e(d, 0xF));
    let clb = f(d, 0x0);
    let clc = f(d, 0x1);
    let iac = f(d, 0x2);
    let cmc = f(d, 0x3);
    let cma = f(d, 0x4);
    let ral = f(d, 0x5);
    let rar = f(d, 0x6);
    let tcc = f(d, 0x7);
    let dac = f(d, 0x8);
    let tcs = f(d, 0x9);
    let stc = f(d, 0xA);
    let daa = f(d, 0xB);
    let kbp = f(d, 0xC);
    let dcl_op = f(d, 0xD);

    // Undefined: 0x02..=0x0F, 0xFE, 0xFF (spec 7.1).
    let undefined = {
        let nop_or_hlt = d.or(&is_nop, &is_hlt);
        let row0 = but_not(d, &r0, &nop_or_hlt);
        let fe = f(d, 0xE);
        let ff = f(d, 0xF);
        any_of(d, &[&row0, &fe, &ff])
    };

    // Lengths and clocks (spec 3.2).
    let two = any_of(d, &[&jcn, &fim, &jun, &jms, &isz]);
    let two_clocks = d.or(&two, &fin);

    // --- values -----------------------------------------------------------------------
    let acc_zero = is(d, &s.acc, 0);
    let rn = read_reg(d, &s.regs, &lo);
    let not_cy = d.not(&s.cy);
    let one4 = d.constant(4, 1);
    let rn_inc = d.add(&rn, &one4);
    let rn_inc_zero = is(d, &rn_inc, 0);
    let inc_carry = is(d, &rn, 15);

    // ADD / ADM: acc + x + cy.   SUB / SBM: acc + ~x + ~cy, so cy = 1 means no borrow.
    let sub_cin = if has(Defect::SubCarryInNotInverted) {
        s.cy.clone()
    } else {
        not_cy.clone()
    };
    let (add_sum, add_cy) = add_carry(d, &s.acc, &rn, &s.cy);
    let not_rn = d.not(&rn);
    let (sub_diff, sub_cy) = add_carry(d, &s.acc, &not_rn, &sub_cin);
    let (adm_sum, adm_cy) = add_carry(d, &s.acc, rdata, &s.cy);
    let not_m = d.not(rdata);
    let (sbm_diff, sbm_cy) = add_carry(d, &s.acc, &not_m, &sub_cin);

    let iac_acc = d.add(&s.acc, &one4);
    let iac_cy = is(d, &s.acc, 15);
    let cma_acc = d.not(&s.acc);
    //   RAL:  cy <- acc[3];  acc <- {acc[2:0], cy}
    //   RAR:  cy <- acc[0];  acc <- {cy, acc[3:1]}
    let acc_lo3 = d.slice(&s.acc, 2, 0);
    let acc_hi3 = d.slice(&s.acc, 3, 1);
    let acc3 = d.bit(&s.acc, 3);
    let acc0 = d.bit(&s.acc, 0);
    let ral_acc = d.concat(&acc_lo3, &s.cy);
    let rar_acc = d.concat(&s.cy, &acc_hi3);
    let zero3 = d.constant(3, 0);
    let tcc_acc = d.concat(&zero3, &s.cy);
    let nine = d.constant(4, 9);
    // DAC: acc + 15; carry out (no borrow) unless acc was 0.
    let fifteen = d.constant(4, 15);
    let dac_acc = d.add(&s.acc, &fifteen);
    let dac_cy = if has(Defect::DacCarry) {
        acc_zero.clone()
    } else {
        d.not(&acc_zero)
    };
    // DAA: adjust when acc > 9 or cy; cy is only ever set.
    let gt9 = d.ult(&nine, &s.acc);
    let adjust = d.or(&gt9, &s.cy);
    let six = d.constant(4, 6);
    let (plus6, plus6_carry) = add_carry(d, &s.acc, &six, &zero1);
    let daa_acc = d.mux(&adjust, &plus6, &s.acc);
    let daa_cy = if has(Defect::DaaClearsCarry) {
        zero1.clone()
    } else {
        let overflow = both(d, &adjust, &plus6_carry);
        d.or(&s.cy, &overflow)
    };
    // KBP: 0,1,2 pass; 4 -> 3; 8 -> 4; every other value -> 15.
    let kbp_acc = {
        let mut v = fifteen.clone();
        let eight_to = if has(Defect::KbpWrongEntry) { 5 } else { 4 };
        for (from, to) in [(0u128, 0u128), (1, 1), (2, 2), (4, 3), (8, eight_to)] {
            let hit = is(d, &s.acc, from);
            let k = d.constant(4, to);
            v = d.mux(&hit, &k, &v);
        }
        v
    };
    // DCL: dcl <- acc[2:0].
    let dcl_value = if has(Defect::DclStoresWrongBits) {
        d.slice(&s.acc, 3, 1)
    } else {
        acc_lo3.clone()
    };

    // --- gated hits -------------------------------------------------------------------
    let g = |d: &mut D, h: &D::V| both(d, &run, h);
    let h_ldm = g(d, &ldm);
    let h_ld = g(d, &ld);
    let h_xch = g(d, &xch);
    let h_add = g(d, &add);
    let h_sub = g(d, &sub);
    let h_bbl = g(d, &bbl);
    let h_inc = g(d, &inc);
    let h_isz = g(d, &isz);
    let h_sbm = g(d, &sbm);
    let h_adm = g(d, &adm);
    let h_reads = {
        let a = any_of(d, &[&rdm, &rdr, &rd0, &rd1, &rd2, &rd3]);
        g(d, &a)
    };
    let h_clb = g(d, &clb);
    let h_clc = g(d, &clc);
    let h_iac = g(d, &iac);
    let h_cmc = g(d, &cmc);
    let h_cma = g(d, &cma);
    let h_ral = g(d, &ral);
    let h_rar = g(d, &rar);
    let h_tcc = g(d, &tcc);
    let h_dac = g(d, &dac);
    let h_tcs = g(d, &tcs);
    let h_stc = g(d, &stc);
    let h_daa = g(d, &daa);
    let h_kbp = g(d, &kbp);
    let h_dcl = g(d, &dcl_op);
    let h_fim = g(d, &fim);
    let h_fin = g(d, &fin);
    let h_jms = g(d, &jms);
    let h_hlt = g(d, &is_hlt);

    // --- ACC ----------------------------------------------------------------------------
    let ten = d.constant(4, 10);
    let tcs_value = d.mux(&s.cy, &ten, &nine); // TCS: cy ? 10 : 9
    let acc_next = chain(
        d,
        &s.acc,
        &[
            (h_ldm, lo.clone()),
            (h_ld, rn.clone()),
            (h_xch.clone(), rn.clone()),
            (h_add.clone(), add_sum),
            (h_sub.clone(), sub_diff),
            (h_bbl.clone(), lo.clone()),
            (h_sbm.clone(), sbm_diff),
            (h_adm.clone(), adm_sum),
            (h_reads, rdata.clone()),
            (h_clb.clone(), zero4.clone()),
            (h_iac.clone(), iac_acc),
            (h_cma, cma_acc),
            (h_ral.clone(), ral_acc),
            (h_rar.clone(), rar_acc),
            (h_tcc.clone(), tcc_acc),
            (h_dac.clone(), dac_acc),
            (h_tcs.clone(), tcs_value),
            (h_daa.clone(), daa_acc),
            (h_kbp, kbp_acc),
        ],
    );

    // --- CY -----------------------------------------------------------------------------
    let one1 = d.constant(1, 1);
    let mut cy_cases = vec![
        (h_add, add_cy),
        (h_sub, sub_cy),
        (h_sbm, sbm_cy),
        (h_adm, adm_cy),
        (h_clb, zero1.clone()),
        (h_clc, zero1.clone()),
        (h_iac, iac_cy),
        (h_cmc, not_cy),
        (h_ral, acc3),
        (h_rar, acc0),
        (h_tcc, zero1.clone()),
        (h_dac, dac_cy),
        (h_tcs, zero1.clone()),
        (h_stc, one1),
        (h_daa, daa_cy),
    ];
    if has(Defect::IncChangesCarry) {
        cy_cases.push((h_inc.clone(), inc_carry));
    }
    let cy_next = chain(d, &s.cy, &cy_cases);

    // --- the register file ----------------------------------------------------------------
    //   XCH Rr: Rr <- old acc          INC/ISZ Rr: Rr <- Rr + 1
    //   FIM Pp: R[2p] <- byte1[7:4], R[2p+1] <- byte1[3:0]        FIN Pp: from fin_byte
    let pair = d.slice(&lo, 3, 1);
    let b1_hi = d.slice(byte1, 7, 4);
    let b1_lo = d.slice(byte1, 3, 0);
    let fin_hi = d.slice(fin_byte, 7, 4);
    let fin_lo = d.slice(fin_byte, 3, 0);
    let h_step = d.or(&h_inc, &h_isz);
    let mut regs_next = Vec::with_capacity(REGISTERS);
    for (i, old) in s.regs.iter().enumerate() {
        let here = is(d, &lo, i as u128);
        let this_pair = is(d, &pair, (i / 2) as u128);
        let mut v = old.clone();
        let we = both(d, &h_xch, &here);
        v = d.mux(&we, &s.acc, &v);
        let we = both(d, &h_step, &here);
        v = d.mux(&we, &rn_inc, &v);
        let we = both(d, &h_fim, &this_pair);
        v = d.mux(&we, if i % 2 == 0 { &b1_hi } else { &b1_lo }, &v);
        let we = both(d, &h_fin, &this_pair);
        v = d.mux(&we, if i % 2 == 0 { &fin_hi } else { &fin_lo }, &v);
        regs_next.push(v);
    }

    // --- the stack (spec 7.3) ---------------------------------------------------------------
    //   sp is the NEXT-WRITE slot.  push v: stack[sp] <- v; sp <- (sp+1) mod 3
    //                               pop   : sp <- (sp-1) mod 3; result stack[sp]
    //   sp = 3 is unreachable but the model stays total ("as built", like Ingot-4).
    let two_slot = has(Defect::TwoSlotStack);
    let two2 = d.constant(2, 2);
    let one2 = d.constant(2, 1);
    let zero2 = d.constant(2, 0);
    // The highest valid slot: 2 (healthy) or 1 (the two-slot mutant).
    let top_slot = if two_slot { one2.clone() } else { two2.clone() };
    let sp_is3 = is(d, &s.sp, 3);
    let past = if two_slot {
        d.ult(&one2, &s.sp)
    } else {
        sp_is3
    };
    let p = d.mux(&past, &top_slot, &s.sp); // sp clamped to a valid slot
    let p_is0 = is(d, &p, 0);
    let p_is_top = d.eq(&p, &top_slot);
    let p_m1 = d.sub(&p, &one2);
    let top_idx = d.mux(&p_is0, &top_slot, &p_m1);
    let top = {
        let t0 = d.bit(&top_idx, 0);
        let t1 = d.bit(&top_idx, 1);
        let low_slots = d.mux(&t0, &s.stack[1], &s.stack[0]);
        d.mux(&t1, &s.stack[2], &low_slots)
    };
    let p_p1 = d.add(&p, &one2);
    let sp_after_push = d.mux(&p_is_top, &zero2, &p_p1);
    let sp_is0 = is(d, &s.sp, 0);
    let sp_m1 = d.sub(&s.sp, &one2);
    let sp_after_pop = d.mux(&sp_is0, &top_slot, &sp_m1);

    // --- the PC (spec 5.2 and 6) -----------------------------------------------------------
    let c1 = d.constant(w, 1);
    let c2 = d.constant(w, 2);
    let pc1 = d.add(&s.pc, &c1);
    let pc2 = d.add(&s.pc, &c2);
    let fall = d.mux(&two, &pc2, &pc1);
    let target12 = d.concat(&lo, byte1);
    let jump_target = if w == 12 {
        target12
    } else {
        d.slice(&target12, w - 1, 0)
    };
    // "Same page" means the page of the address AFTER the instruction (F1).
    let own = has(Defect::PageFromOwnAddress);
    let after2 = if own { &s.pc } else { &pc2 };
    let after1 = if own { &s.pc } else { &pc1 };
    let near_target = in_page(d, w, after2, byte1);
    let pair_even = d.concat(&pair, &zero1);
    let one1b = d.constant(1, 1);
    let pair_odd = d.concat(&pair, &one1b);
    let r_even = read_reg(d, &s.regs, &pair_even);
    let r_odd = read_reg(d, &s.regs, &pair_odd);
    let pair_value = d.concat(&r_even, &r_odd);
    let jin_target = in_page(d, w, after1, &pair_value);

    // JCN (spec 6.1): c3 invert, c2 acc==0, c1 cy, c0 test pin == 0.
    let (c0, c1b, c2b, c3) = (d.bit(&lo, 0), d.bit(&lo, 1), d.bit(&lo, 2), d.bit(&lo, 3));
    let by_zero = both(d, &c2b, &acc_zero);
    let by_cy = both(d, &c1b, &s.cy);
    let by_pin = but_not(d, &c0, input.test);
    let any = any_of(d, &[&by_zero, &by_cy, &by_pin]);
    let taken = d.xor(&c3, &any);
    let jcn_taken = both(d, &jcn, &taken);
    // ISZ branches on the NEW value (spec 6.2).
    let isz_zero = if has(Defect::IszBranchesOnOldValue) {
        is(d, &rn, 0)
    } else {
        rn_inc_zero
    };
    let isz_taken = but_not(d, &isz, &isz_zero);

    let pc_run = chain(
        d,
        &fall,
        &[
            (jcn_taken, near_target.clone()),
            (isz_taken, near_target),
            (jin, jin_target),
            (jun, jump_target.clone()),
            (jms, jump_target),
            (bbl, top),
        ],
    );
    let pc_next = d.mux(&run, &pc_run, &s.pc);

    // --- the stack, written (JMS pushes the address after the operand byte) -----------------
    let push_value = if has(Defect::JmsPushesPcPlus1) {
        &pc1
    } else {
        &pc2
    };
    let mut stack_next = Vec::with_capacity(3);
    for (i, old) in s.stack.iter().enumerate() {
        let here = is(d, &p, i as u128);
        let we = both(d, &h_jms, &here);
        stack_next.push(d.mux(&we, push_value, old));
    }
    let sp_next = chain(d, &s.sp, &[(h_jms, sp_after_push), (h_bbl, sp_after_pop)]);

    // --- HALTED and DCL -------------------------------------------------------------------
    let hlt_on = d.constant(1, u128::from(isa.hlt_enable));
    let halts = both(d, &h_hlt, &hlt_on);
    let halted_next = d.or(&s.halted, &halts);
    let dcl_next = d.mux(&h_dcl, &dcl_value, &s.dcl);

    // --- io, the cbus4 request (spec 3.1) ---------------------------------------------------
    let src_strobe = both(d, &run, &src);
    // Every E-row byte except WRR (E2), WPM (E3) and RDR (EA) uses the RAM lines.
    let ram_data_op = any_of(
        d,
        &[
            &wrm, &wmp, &wr0, &wr1, &wr2, &wr3, &sbm, &rdm, &adm, &rd0, &rd1, &rd2, &rd3,
        ],
    );
    let ram_op = d.or(&ram_data_op, &src);
    let cm_ram_on = both(d, &run, &ram_op);
    let rom_op = d.or(&wrr, &rdr);
    let cm_rom = both(d, &run, &rom_op);
    // decode(dcl) in the single-chip-per-bank profile: one-hot on dcl[1:0] (dcl[2] unused).
    let decoded = {
        let bank = d.slice(&s.dcl, 1, 0);
        let mut v = zero4.clone();
        for k in 0..4u128 {
            let hit = is(d, &bank, k);
            let line = d.constant(4, 1 << k);
            v = d.mux(&hit, &line, &v);
        }
        v
    };
    let cm_ram = d.mux(&cm_ram_on, &decoded, &zero4);
    let data_on = {
        let a = d.or(&cm_rom, &cm_ram_on);
        but_not(d, &a, &src_strobe)
    };
    let opa = d.mux(&data_on, &lo, &zero4);
    let wdata = d.mux(&data_on, &s.acc, &zero4);
    let src_value = d.mux(&src_strobe, &pair_value, &zero8);

    // --- lengths, clocks, tag (spec 3.2 and 3.3) ------------------------------------------
    let len2 = d.constant(2, 2);
    let len1 = d.constant(2, 1);
    let len = d.mux(&two, &len2, &len1);
    let consumed = d.mux(&run, &len, &zero2);
    let clk_run = d.mux(&two_clocks, &len2, &len1);
    let clocks = d.mux(&run, &clk_run, &len1);
    let done_1 = {
        let is_two = is(d, &clocks, 2);
        d.not(&is_two)
    };
    // Disabled wins over Halted, which wins over the byte-based tags.
    let tag = {
        let t0 = d.constant(3, 0);
        let t_undef = d.constant(3, u128::from(Tag::UndefinedAsNop.code()));
        let t_hlt_off = d.constant(3, u128::from(Tag::HltDisabled.code()));
        let t_halted = d.constant(3, u128::from(Tag::Halted.code()));
        let t_disabled = d.constant(3, u128::from(Tag::Disabled.code()));
        let hlt_off = but_not(d, &is_hlt, &hlt_on);
        let v = d.mux(&undefined, &t_undef, &t0);
        let v = d.mux(&hlt_off, &t_hlt_off, &v);
        let v = d.mux(&s.halted, &t_halted, &v);
        d.mux(input.core_en, &v, &t_disabled)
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
            dcl: dcl_next,
        },
        io: Io {
            exec: run,
            src_strobe,
            src: src_value,
            cm_rom,
            cm_ram,
            opa,
            wdata,
        },
        consumed,
        clocks,
        done_1,
        tag,
    }
}
