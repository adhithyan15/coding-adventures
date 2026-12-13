//! The toy multi-cycle machine of the `refine` tests (VER18 5.6): an accumulator CPU with an
//! external ROM, 1-byte and 2-byte instructions, a phase flop and an address output.
//!
//! ```text
//!   ROM byte b (4 bits):  b[3] = "two bytes"   b[2:0] = payload
//!
//!   1-byte instruction (b[3] = 0):   acc <- acc + b[2:0]                pc <- pc + 1     1 clock
//!   2-byte instruction (b[3] = 1):   acc <- acc + b[2:0] + b'[2:0]      pc <- pc + 2     2 clocks
//!                                    (b' is the byte at pc + 1, read at clock 2)
//!
//!   netlist state, in flop order. The flat netlist orders flops by the name of their `Q`
//!   wire, so the raw state bit numbers of the cut are alphabetical, not creation order:
//!
//!     bit   0..3   acc     the accumulator
//!     bit   3..6   lat     the payload of the first byte, held for clock 2 (0 otherwise)
//!     bit   6..9   pc      the program counter
//!     bit   9      phase   0 at a boundary; 1 between the two clocks of a 2-byte instruction
//!     bit  10      z       a hold register: reset to 0, never changed (the Inv-dependent bug)
//!
//!   outputs:  addr (3)  = pc + phase   a MEMORY port: the ROM address of this clock
//!             acc  (3)  = acc          an OPTIONAL observed pin
//!             ph   (1)  = phase        ignored
//! ```
//!
//! `Inv` of the correct claim has two conjuncts, and each is *needed*:
//!
//! ```text
//!   !z                       the adder's carry-in is z: with z = 1 the sum is off by one
//!   phase = 0  ->  lat = 0   the operand `lat` is added at every firing clock: a 1-byte
//!                            instruction adds the stale `lat` unless it is 0
//! ```
//!
//! `Boundary` is `phase = 0`. The netlist and the specification each have a table of bugs
//! ([`ToyNet`], [`ToyBug`]); the correct pair is `ToyNet::Good` and `ToyBug::None`.
#![allow(dead_code)]

use super::{flat, StateLow};
use gate_netlist_format::Netlist;
use hnl_builder::{NetlistBuilder, Sig};
use hnl_flat::FlatNetlist;
use hw_proof::{AbsMap, BvDomain, FieldDef, Machine, Pred, Refinement, SpecIo};

/// The netlist variants: one correct, the rest each carrying one bug.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToyNet {
    Good,
    /// `addr` tied to constant 0.
    AddrZero,
    /// `addr = (pc + phase) xor rom[2:0]`: the ROM byte of the same clock in the address cone.
    AddrXorRom,
    /// As [`ToyNet::AddrXorRom`], plus a spare input pin `spare` that nothing reads: the netlist of
    /// the data-input misdeclaration test (the real ROM byte is declared a control input, or an
    /// `Env` pins it, and `spare` is declared the data input).
    AddrXorRomSpare,
    /// `addr = (pc + phase) xor lat`: the latched payload in the address (a state bit).
    AddrXorLat,
    /// `phase` is sticky: once 1, it stays 1 (the instruction never finishes).
    NeverFinishes,
    /// A 2-byte instruction advances `pc` by 1 instead of 2.
    PcNoSkip,
    /// The second byte's payload is not added (`lat` is dropped from the sum).
    AccIgnoresLat,
    /// `phase` has no reset: the refinement still holds (it starts from a boundary state),
    /// but one reset clock does not reach a boundary state (the second form of `reset`).
    PhaseNoReset,
    /// The bit that says "two bytes" is ignored: every instruction takes one clock. Correct
    /// against a specification whose `done_1` is always 1 ([`ToyBug::DoneAlways`]), where no
    /// instruction is ever mid-way, so the (b') obligation can never be exercised.
    OneByte,
    /// The optional pin `acc` is wrong at clock 1 of a 2-byte instruction only (`acc[0]` is
    /// flipped when `phase = 0` and `rom[3] = 1`): (d) must be checked at every clock `1..=c`,
    /// not only at clock `c`.
    AccOutGlitch,
    /// The payload `lat` is dropped from the sum when the second byte is 15 (`rom = 1111` at
    /// phase 1): wrong only where `Env` (`rom /= 15`) does not reach, so `Env` must be asserted
    /// at clock 2 as well as at clock 1.
    RomFifteenBug,
    /// `z` has no reset: one reset clock leaves `Inv` (`!z`) false while `Boundary`, `Init_A`
    /// and the other `Inv` conjunct hold (the second form must check `Inv(d)`).
    ZNoReset,
    /// An extra output `dbg` whose logic (cells built first) feeds nothing else: a mutation of
    /// those cells cannot change what any obligation compares.
    DbgOutput,
    /// [`ToyNet::PcNoSkip`] (every 2-byte instruction is wrong), plus a synchronous reset of
    /// every flop whenever `rom[3] = 1` (every 2-byte opcode). The netlist of the "`Rst` as an
    /// `Env`" attack: with `Rst = rst | rom[3]` the second form of `reset` holds (the netlist
    /// really does reset on those bytes) and the refinement, which assumes `NOT Rst`, never
    /// sees a 2-byte instruction.
    PcNoSkipRomReset,
    /// [`ToyNet::AddrXorRomSpare`] (the ROM byte in the address cone, and a spare pin), plus
    /// a synchronous reset of every flop whenever `rom[2:0] /= 0`: the first attack with its
    /// `Env` (`rom[2:0] = 0`) moved into `Rst = rst | rom[2:0] /= 0`.
    AddrXorRomSpareRomReset,
    /// The correct CPU plus a control pin `test` (input port 3, after `rom`) that clears every
    /// flop synchronously when high. The specification knows no such pin, so the netlist is
    /// wrong whenever `test = 1`; `Rst = rst | test` hides exactly that (the "control pin in
    /// `Rst`" attack: a TEST pin that a conditional jump reads, excluded from the claim).
    TestPinReset,
}

fn half_inc(b: &mut NetlistBuilder, x: &[Sig], by: Sig) -> Vec<Sig> {
    // x + by, 3 bits: ripple of half adders.
    let mut carry = by;
    let mut out = Vec::new();
    for &bit in x {
        out.push(b.xor(bit, carry));
        carry = b.and(bit, carry);
    }
    out
}

fn adder3(b: &mut NetlistBuilder, x: &[Sig], y: &[Sig], cin: Sig) -> Vec<Sig> {
    let mut carry = cin;
    let mut out = Vec::new();
    for k in 0..3 {
        let s = b.cell("XOR3", &[x[k], y[k], carry]);
        let xy = b.and(x[k], y[k]);
        let xc = b.and(x[k], carry);
        let yc = b.and(y[k], carry);
        carry = b.or_n(&[xy, xc, yc]);
        out.push(s);
    }
    out
}

/// The toy CPU as an HNL netlist (before flattening).
pub fn toy_cpu_hnl(v: ToyNet) -> Netlist {
    let mut b = NetlistBuilder::new("toycpu");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let rom = b.input("rom", 4);
    // The two `...RomReset` variants are their base variant plus a reset network that reads
    // the ROM byte; everything else about them is the base.
    let pc_no_skip = matches!(v, ToyNet::PcNoSkip | ToyNet::PcNoSkipRomReset);
    let xor_rom_spare = matches!(v, ToyNet::AddrXorRomSpare | ToyNet::AddrXorRomSpareRomReset);
    let _spare = xor_rom_spare.then(|| b.input_bit("spare"));
    let test = (v == ToyNet::TestPinReset).then(|| b.input_bit("test"));
    let pc = b.wires("pc", 3);
    let acc = b.wires("acc", 3);
    let phase = b.wire("phase");
    let lat = b.wires("lat", 3);
    let z = b.wire("z");
    let zero = b.konst(false);
    let one = b.konst(true);

    if v == ToyNet::DbgOutput {
        let d1 = b.xor(rom[0], rom[1]);
        let d2 = b.and(d1, rom[2]);
        let d3 = b.or(d2, rom[3]);
        b.output_sig("dbg", d3);
    }
    let b3 = if v == ToyNet::OneByte { zero } else { rom[3] };
    let nb3 = b.not(b3);
    let nphase = b.not(phase);
    let fire = b.or(phase, nb3);

    // pc + 1, pc + 2.
    let inc1 = half_inc(&mut b, &pc, one);
    let inc2 = vec![pc[0], b.not(pc[1]), b.xor(pc[2], pc[1])];
    let skip = if pc_no_skip { &inc1 } else { &inc2 };
    let hold_or_inc: Vec<Sig> = (0..3).map(|k| b.mux(inc1[k], pc[k], b3)).collect();
    let pc_next: Vec<Sig> = (0..3)
        .map(|k| b.mux(hold_or_inc[k], skip[k], phase))
        .collect();

    // phase' and lat'.
    let go = b.and(nphase, b3);
    let phase_next = if v == ToyNet::NeverFinishes {
        b.or(phase, b3)
    } else {
        go
    };
    let lat_next: Vec<Sig> = (0..3).map(|k| b.and(go, rom[k])).collect();

    // acc' = fire ? acc + rom[2:0] + z + lat : acc.
    let payload = [rom[0], rom[1], rom[2]];
    let sum1 = adder3(&mut b, &acc, &payload, z);
    let sum2 = if v == ToyNet::AccIgnoresLat {
        sum1.clone()
    } else {
        let lat_used: Vec<Sig> = if v == ToyNet::RomFifteenBug {
            let lo = b.and(rom[0], rom[1]);
            let hi = b.and(rom[2], rom[3]);
            let all = b.and(lo, hi);
            let kill = b.and(phase, all);
            let keep = b.not(kill);
            (0..3).map(|k| b.and(lat[k], keep)).collect()
        } else {
            lat.clone()
        };
        adder3(&mut b, &sum1, &lat_used, zero)
    };
    let acc_next: Vec<Sig> = (0..3).map(|k| b.mux(acc[k], sum2[k], fire)).collect();

    // The hostile reset of the `...RomReset` variants: `keep = 0` on the ROM bytes that
    // "reset", and every flop's D input is ANDed with it (a synchronous clear to 0, which is
    // the reset value of every flop). `None` for every other variant: no cell is added and
    // their netlists are what they always were.
    let keep: Option<Sig> = match v {
        ToyNet::PcNoSkipRomReset => Some(b.not(rom[3])),
        ToyNet::AddrXorRomSpareRomReset => {
            let any = b.or_n(&[rom[0], rom[1], rom[2]]);
            Some(b.not(any))
        }
        ToyNet::TestPinReset => test.map(|t| b.not(t)),
        _ => None,
    };
    let clear = |b: &mut NetlistBuilder, d: Sig| match keep {
        Some(k) => b.and(d, k),
        None => d,
    };
    let pc_next: Vec<Sig> = pc_next.iter().map(|&d| clear(&mut b, d)).collect();
    let acc_next: Vec<Sig> = acc_next.iter().map(|&d| clear(&mut b, d)).collect();
    let phase_next = clear(&mut b, phase_next);
    let lat_next: Vec<Sig> = lat_next.iter().map(|&d| clear(&mut b, d)).collect();

    for k in 0..3 {
        b.dff_r_into(pc_next[k], clk, rst, pc[k]);
    }
    for k in 0..3 {
        b.dff_r_into(acc_next[k], clk, rst, acc[k]);
    }
    if v == ToyNet::PhaseNoReset {
        b.dff_into(phase_next, clk, phase);
    } else {
        b.dff_r_into(phase_next, clk, rst, phase);
    }
    for k in 0..3 {
        b.dff_r_into(lat_next[k], clk, rst, lat[k]);
    }
    let z_next = b.buf(z);
    let z_next = clear(&mut b, z_next);
    if v == ToyNet::ZNoReset {
        b.dff_into(z_next, clk, z);
    } else {
        b.dff_r_into(z_next, clk, rst, z);
    }

    // addr = pc + phase.
    let addr_good = half_inc(&mut b, &pc, phase);
    let addr: Vec<Sig> = match v {
        ToyNet::AddrZero => vec![zero, zero, zero],
        ToyNet::AddrXorRom | ToyNet::AddrXorRomSpare | ToyNet::AddrXorRomSpareRomReset => {
            (0..3).map(|k| b.xor(addr_good[k], rom[k])).collect()
        }
        ToyNet::AddrXorLat => (0..3).map(|k| b.xor(addr_good[k], lat[k])).collect(),
        _ => addr_good,
    };
    b.output_bus("addr", &addr);
    let acc_out: Vec<Sig> = if v == ToyNet::AccOutGlitch {
        let glitch = b.and(nphase, rom[3]);
        let flipped = b.xor(acc[0], glitch);
        vec![flipped, acc[1], acc[2]]
    } else {
        acc.clone()
    };
    b.output_bus("acc", &acc_out);
    b.output_sig("ph", phase);
    b.finish().expect("the toy cpu builds")
}

/// The toy CPU, flattened.
pub fn toy_cpu(v: ToyNet) -> FlatNetlist {
    flat(toy_cpu_hnl(v))
}

/// The input port numbers of the toy CPU (`clk`, `rst`, `rom`).
pub const PORT_RST: usize = 1;
pub const PORT_ROM: usize = 2;
/// The fourth input port of the variants that have one (`spare`, or `test`).
pub const PORT_EXTRA: usize = 3;

/// `Boundary` conjunct: `phase = 0`.
pub struct PhaseLow;

impl Pred for PhaseLow {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let p = d.bit(&io.state, 9);
        d.not(&p)
    }
}

/// `Inv` conjunct: `phase = 0 -> lat = 0`.
pub struct LatClearInPhase0;

impl Pred for LatClearInPhase0 {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let p = d.bit(&io.state, 9);
        let lat = d.slice(&io.state, 5, 3);
        let zero = d.constant(3, 0);
        let clear = d.eq(&lat, &zero);
        d.or(&p, &clear)
    }
}

/// The abstraction map of the correct claim.
pub fn toy_abs() -> AbsMap {
    AbsMap::new()
        .field_range("pc", 6, 3)
        .field_range("acc", 0, 3)
        .control(&[3, 4, 5, 9, 10])
}

/// Where the specification of the toy machine is wrong on purpose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToyBug {
    None,
    /// `done_1` reads the input of clock 2 (not causal).
    DoneReadsFuture,
    /// `obs_1` reads the input of clock 1 (the ROM has zero latency: not causal for `obs`).
    ObsReadsNow,
    /// `ext` at clock 1 reads the input of clock 2.
    ExtReadsFuture,
    /// `step` adds the payload twice (a wrong specification).
    StepWrong,
    /// `obs_2` says the address is `pc` (not `pc + 1`): a wrong specification.
    ObsWrongAddr,
    /// `done_1` says every instruction is done after one clock.
    DoneAlways,
    /// `Init_A` is unsatisfiable by the reset image: it asks `acc = 1`.
    InitWrong,
    /// Two classes, the second of which is empty under Boundary (`b[3] = 1 and b[3] = 0`).
    EmptyClass,
}

/// The specification machine of the toy CPU.
pub struct ToyIsa {
    pub bug: ToyBug,
    /// Declare the two instruction classes (`short`, `long`).
    pub cases: bool,
}

impl ToyIsa {
    pub fn good() -> ToyIsa {
        ToyIsa {
            bug: ToyBug::None,
            cases: false,
        }
    }
    pub fn with_bug(bug: ToyBug) -> ToyIsa {
        ToyIsa { bug, cases: false }
    }
}

fn rom_of<D: BvDomain>(ins: &[SpecIo<D::V>], clock0: usize) -> D::V {
    ins[clock0].inputs[PORT_ROM].clone()
}

impl Machine for ToyIsa {
    fn fields(&self) -> Vec<FieldDef> {
        vec![FieldDef::new("pc", 3), FieldDef::new("acc", 3)]
    }

    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        // e = [imm (3), two (1)]
        let one = d.constant(3, 1);
        let two = d.constant(2, 0);
        let two = d.concat(&two, &e[1]);
        let inc = d.add(&one, &two);
        let pc = d.add(&a[0], &inc);
        let acc = d.add(&a[1], &e[0]);
        let acc = if self.bug == ToyBug::StepWrong {
            d.add(&acc, &e[0])
        } else {
            acc
        };
        Ok(vec![pc, acc])
    }

    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        let z3 = d.constant(3, 0);
        let want = d.constant(3, u128::from(self.bug == ToyBug::InitWrong));
        let p = d.eq(&a[0], &z3);
        let c = d.eq(&a[1], &want);
        Ok(d.and(&p, &c))
    }

    fn ext<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        let first = if self.bug == ToyBug::ExtReadsFuture && k == 1 {
            rom_of::<D>(ins, 1)
        } else {
            rom_of::<D>(ins, 0)
        };
        let p1 = d.slice(&first, 2, 0);
        if k == 1 {
            let no = d.constant(1, 0);
            Ok(vec![p1, no])
        } else {
            let second = rom_of::<D>(ins, 1);
            let p2 = d.slice(&second, 2, 0);
            let sum = d.add(&p1, &p2);
            let yes = d.constant(1, 1);
            Ok(vec![sum, yes])
        }
    }

    fn done<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        _a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        if k >= 2 || self.bug == ToyBug::DoneAlways {
            return Ok(d.constant(1, 1));
        }
        let src = if self.bug == ToyBug::DoneReadsFuture {
            rom_of::<D>(ins, 1)
        } else {
            rom_of::<D>(ins, 0)
        };
        let b3 = d.bit(&src, 3);
        Ok(d.not(&b3))
    }

    fn obs<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        // [addr (memory port), acc (optional port)]
        let addr = if k == 1 {
            if self.bug == ToyBug::ObsReadsNow {
                let r = rom_of::<D>(ins, 0);
                let low = d.slice(&r, 2, 0);
                d.xor(&a[0], &low)
            } else {
                a[0].clone()
            }
        } else if self.bug == ToyBug::ObsWrongAddr {
            a[0].clone()
        } else {
            let one = d.constant(3, 1);
            d.add(&a[0], &one)
        };
        Ok(vec![addr, a[1].clone()])
    }

    fn cases(&self) -> Vec<String> {
        if self.cases || self.bug == ToyBug::EmptyClass {
            vec!["short".to_string(), "long".to_string()]
        } else {
            Vec::new()
        }
    }

    fn case<D: BvDomain>(
        &self,
        d: &mut D,
        j: usize,
        _a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        let b3 = d.bit(&ins[0].inputs[PORT_ROM], 3);
        Ok(match (j, self.bug) {
            (0, _) => d.not(&b3),
            (_, ToyBug::EmptyClass) => {
                let nb = d.not(&b3);
                d.and(&b3, &nb)
            }
            _ => b3,
        })
    }
}

/// Everything a toy claim borrows, owned in one place so a test can build a [`Refinement`]
/// without a tangle of lifetimes.
pub struct ToyParts {
    pub isa: ToyIsa,
    pub phase0: PhaseLow,
    pub zlow: StateLow,
    pub lat_clear: LatClearInPhase0,
    pub rst: super::RstInput,
}

pub const TOY_SRC: &str = "toy isa 1";

impl ToyParts {
    pub fn new(isa: ToyIsa) -> ToyParts {
        ToyParts {
            isa,
            phase0: PhaseLow,
            zlow: StateLow(10),
            lat_clear: LatClearInPhase0,
            rst: super::RstInput,
        }
    }

    pub fn good() -> ToyParts {
        ToyParts::new(ToyIsa::good())
    }

    /// The refinement of the correct claim (K = 2).
    pub fn refinement(&self) -> Refinement<'_> {
        Refinement::new(&self.isa, TOY_SRC, 2)
            .abs(toy_abs())
            .boundary("phase0", &self.phase0)
            .inv(&self.zlow)
            .inv(&self.lat_clear)
            .rst(&self.rst)
            .observe_memory("addr")
            .observe("acc")
            .ignore_output("ph")
            .data_input("rom")
            .reset_input("rst")
    }
}

// -------------------------------------------------------------------- the oracle --

fn val(bits: &[bool]) -> u8 {
    bits.iter()
        .enumerate()
        .fold(0, |a, (k, &b)| a | (u8::from(b) << k))
}

/// What the oracle is asked about: the bound `K` and which `Inv` conjuncts the claim assumes
/// (and so which the end state must satisfy). `Boundary` is always `phase = 0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OracleCfg {
    pub k: usize,
    pub inv_z: bool,
    pub inv_lat: bool,
}

pub const FULL: OracleCfg = OracleCfg {
    k: 2,
    inv_z: true,
    inv_lat: true,
};

/// **The explicit-state oracle** of the toy refinement: it runs the netlist on
/// `hnl_flat::Machine` (the cycle model, which shares no code with the AIG the engine proves
/// over) from state `s` with the inputs `i` of two clocks (`rst`, `rom[0..4]` each), and
/// checks every obligation of VER18 5.6 against a plain-Rust model of the toy ISA (which
/// shares no code with [`ToyIsa`]).
///
/// `None` when the point is outside the premise (the start state is not a boundary state
/// satisfying the assumed `Inv`, or `Rst` is asserted at a clock). Otherwise the obligations
/// violated: `"(a)"`, `"(b')"`, `"(b)"`, `"(c)"`, `"(d)"`, in the order found, without
/// repeats. A point where the instruction needs more clocks than `K` has only `"(a)"`.
pub fn toy_oracle_cfg(
    m: &mut hnl_flat::Machine,
    s: &[bool],
    i: &[bool],
    cfg: OracleCfg,
) -> Option<Vec<&'static str>> {
    if s[9] || (cfg.inv_z && s[10]) || (cfg.inv_lat && val(&s[3..6]) != 0) || i[0] || i[5] {
        return None;
    }
    let (rom1, rom2) = (val(&i[1..5]), val(&i[6..10]));
    let two = rom1 & 8 != 0;
    let c: usize = if two { 2 } else { 1 };
    if c > cfg.k {
        return Some(vec!["(a)"]);
    }
    let (pc, acc) = (val(&s[6..9]), val(&s[0..3]));
    // The specification adds the payloads; the netlist's own `z` and `lat` are what the
    // cycle model reports, never what the specification assumes.
    let imm = ((rom1 & 7) + if two { rom2 & 7 } else { 0 }) & 7;
    let (pc_want, acc_want) = ((pc + c as u8) & 7, (acc + imm) & 7);
    m.set_state(s).expect("the state has the right width");
    let mut v: Vec<&'static str> = Vec::new();
    let push = |v: &mut Vec<&'static str>, t: &'static str| {
        if !v.contains(&t) {
            v.push(t);
        }
    };
    for k in 0..c {
        let mut ins = vec![false];
        ins.extend_from_slice(&i[5 * k..5 * k + 5]);
        let o = m.step(&ins).expect("the cycle model steps");
        if val(&o[0..3]) != (pc + k as u8) & 7 || val(&o[3..6]) != acc {
            push(&mut v, "(d)");
        }
        if k + 1 < c && !m.state()[9] {
            push(&mut v, "(b')");
        }
    }
    let end = m.state();
    if end[9] || (cfg.inv_z && end[10]) || (cfg.inv_lat && val(&end[3..6]) != 0) {
        push(&mut v, "(b)");
    }
    if val(&end[6..9]) != pc_want || val(&end[0..3]) != acc_want {
        push(&mut v, "(c)");
    }
    Some(v)
}

/// [`toy_oracle_cfg`] for the correct claim (`K = 2`, both `Inv` conjuncts).
pub fn toy_oracle_with(
    m: &mut hnl_flat::Machine,
    s: &[bool],
    i: &[bool],
) -> Option<Vec<&'static str>> {
    toy_oracle_cfg(m, s, i, FULL)
}

/// [`toy_oracle_with`] on a fresh machine.
pub fn toy_oracle(net: &FlatNetlist, s: &[bool], i: &[bool]) -> Option<Vec<&'static str>> {
    let mut m = hnl_flat::Machine::new(net).expect("the netlist runs");
    toy_oracle_with(&mut m, s, i)
}

/// The oracle over **every** start state of the claim's premise and every input pair: the
/// violations that occur anywhere. Empty: the refinement holds.
pub fn toy_oracle_exhaustive_cfg(net: &FlatNetlist, cfg: OracleCfg) -> Vec<&'static str> {
    let mut m = hnl_flat::Machine::new(net).expect("the netlist runs");
    let mut all: Vec<&'static str> = Vec::new();
    // Free state bits: acc (0..3), pc (6..9); lat (3..6) unless assumed 0; z (10) unless
    // assumed 0. phase (9) is 0 (Boundary).
    let mut free: Vec<usize> = vec![0, 1, 2, 6, 7, 8];
    if !cfg.inv_lat {
        free.extend([3, 4, 5]);
    }
    if !cfg.inv_z {
        free.push(10);
    }
    for st in 0..(1u32 << free.len()) {
        let mut s = vec![false; 11];
        for (n, &b) in free.iter().enumerate() {
            s[b] = (st >> n) & 1 == 1;
        }
        for r in 0..256u32 {
            let mut i = vec![false; 10];
            for b in 0..4 {
                i[1 + b] = (r >> b) & 1 == 1;
                i[6 + b] = (r >> (4 + b)) & 1 == 1;
            }
            for t in toy_oracle_cfg(&mut m, &s, &i, cfg).expect("in the premise") {
                if !all.contains(&t) {
                    all.push(t);
                }
            }
        }
    }
    all
}

/// [`toy_oracle_exhaustive_cfg`] for the correct claim.
pub fn toy_oracle_exhaustive(net: &FlatNetlist) -> Vec<&'static str> {
    toy_oracle_exhaustive_cfg(net, FULL)
}

/// `Rst = rst & rom[0]`: a narrower reset predicate than `RstInput` (reset clears every flop
/// whatever the ROM byte is, so the second form holds under it). It reads the data input
/// `rom`, so a refinement that observes a memory port is refused with it (VER18 5.6: `Rst`
/// reads reset inputs only); a refinement without a memory port may use it.
pub struct RstAndRom0;

impl Pred for RstAndRom0 {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let b = d.bit(&io.inputs[PORT_ROM], 0);
        d.and(&io.inputs[PORT_RST], &b)
    }
}

/// `Env`: `rom /= 15` (the ROM byte of this clock is not 1111). It reads the data input
/// `rom`: allowed only on a refinement that observes no memory port (VER18 5.6).
pub struct RomNot15;

impl Pred for RomNot15 {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let fifteen = d.constant(4, 15);
        let is = d.eq(&io.inputs[PORT_ROM], &fifteen);
        d.not(&is)
    }
}
