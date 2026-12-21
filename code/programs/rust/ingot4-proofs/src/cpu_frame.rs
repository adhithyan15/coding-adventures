//! # The first-byte frame: what the first clock of a two-byte instruction does (VER18 5.6, 7.6)
//!
//! `cpu.txt` proves that **instruction boundaries** agree with the ISA model: from a boundary
//! state, one or two clocks equal one ISA step. It says nothing about the state in the middle of
//! a two-byte instruction, the one clock after the first byte. The mutation audit
//! (`mutation.rs`, issue #22224) found the hole: replacing the `phase` pin of the cell that
//! gates a register write with a constant 1 makes the netlist clobber register pair `r10:r11`
//! on the first byte of an `FIM`; the second clock then overwrites the same pair, so no
//! boundary and no port ever shows it, and every claim of `cpu.txt` stays UNSAT.
//!
//! This file states the missing piece, as a one-clock `refine` claim (`K = 1`) next to the
//! boundary claim, in the same receipt style:
//!
//! ```text
//!   for every state s with  phase = 0  and  Inv(s)   and ANY first ROM byte b1 and any TEST:
//!
//!       one clock of the netlist          ==        FRAME(abs(s), b1)
//!
//!   FRAME(a, b1) =
//!     if b1 starts a two-byte instruction and the machine is not halted
//!         a with  pc := PC + 1  (the address of the second byte, from the ISA model),
//!                 phase := 1,  ir := b1;           every other field unchanged
//!     else
//!         the ISA step of (a, b1)  with  phase := 0,  ir := ir     (one clock, as `cpu.txt`)
//! ```
//!
//! "Every other field unchanged" is the frame: the sixteen registers, `ACC`, `CY`, the three
//! stack entries, the stack pointer and `HALTED`. It is exactly what the ISA model implies for
//! the first byte of a two-byte instruction: the model has no state between the two bytes, so
//! nothing the first byte can execute is architectural. The netlist agrees (its table in
//! `top.rs`: phase 0 of `JCN FIM JUN JMS` is `IR <- rom_data, phase <- 1, PC <- PC + 1` and
//! nothing else), and `IR` is loaded **only** when `next_phase` is high, so it holds on every
//! other clock: the `else` branch keeps `ir`. The observed pins are `rom_addr` (the fetch
//! address of the clock), `cy` and `halted`; the pins presented in phase 1 are functions of the
//! next state and so are covered by the next state's fields (`rom_addr` **is** the PC flops).
//!
//! The claim is three rows, as `cpu.txt` has for the refinement: the stack-pointer invariant,
//! the second-form reset (the reset image is a boundary state, satisfies the invariant, and
//! `FRAME`'s initial state: every ISA field 0, `phase` 0, `ir` 0) and the refinement itself,
//! citing both. They are emitted into their own receipt, `receipts/cpu-frame.txt`, so the
//! existing receipts and the evidence manifest derived from them do not change.
//!
//! ## Honest reading
//!
//! The claim says the first clock of every two-byte instruction (and every other first clock) is
//! the frame above, for every ROM byte. It does not say anything about the second clock (that is
//! `cpu.txt`). Together, the two say every one of the (at most) two clocks of an instruction is
//! right, not only the end state.

use crate::cpu::{self, Cpus};
use crate::cpu_spec::{
    is_two_byte, CpuParts, LengthRule, TopLayout, CPU_RST, ORACLE_FROM_KIT, PORT_ROM, PORT_TEST,
};
use hnl_flat::FlatNetlist;
use hw_proof::{
    AbsMap, BvDomain, Claim, Failure, FieldDef, Generated, Job, Machine, Pred, Refinement, SpecIo,
};
use ingot4_isa::state::{field_widths, State, FIELD_COUNT, FIELD_NAMES};
use ingot4_isa::Isa;

/// The receipt, relative to the program directory.
pub const DEFAULT_RECEIPT: &str = "receipts/cpu-frame.txt";

/// The text the receipt's `spec` column hashes: this file.
pub const FRAME_SRC: &str = include_str!("cpu_frame.rs");

/// The claim id prefix of the frame claims of the CPU at width `w`.
pub fn frame_id(w: usize) -> String {
    format!("{}/frame", cpu::cpu_id(w))
}

/// The id of the stack-pointer invariant of the frame receipt.
pub fn frame_inv_id(w: usize) -> String {
    format!("{}/inv/stack-ptr", frame_id(w))
}

/// The id of the second-form reset claim of the frame receipt.
pub fn frame_reset_id(w: usize) -> String {
    format!("{}/reset", frame_id(w))
}

/// A deliberate fault in the frame, for the tests of the test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameFault {
    /// The healthy frame.
    None,
    /// The first byte also clears `ACC` (a frame that is too weak by one field).
    ClobbersAcc,
    /// The first byte does not advance the PC.
    KeepsPc,
}

/// The one-clock specification machine: the ISA fields, the phase flop and the instruction
/// register (module documentation).
#[derive(Clone, Copy, Debug)]
pub struct FrameMachine {
    isa: Isa,
    rule: LengthRule,
    fault: FrameFault,
}

impl FrameMachine {
    /// The healthy machine at PC width `w`.
    pub fn new(w: usize) -> Result<FrameMachine, String> {
        Ok(FrameMachine {
            isa: Isa::new(w).map_err(|e| e.to_string())?,
            rule: LengthRule::Correct,
            fault: FrameFault::None,
        })
    }

    /// The same machine with a wrong instruction-length rule (a test of the test).
    pub fn with_length_rule(mut self, rule: LengthRule) -> FrameMachine {
        self.rule = rule;
        self
    }

    /// The same machine with a wrong frame (a test of the test).
    pub fn with_fault(mut self, fault: FrameFault) -> FrameMachine {
        self.fault = fault;
        self
    }
}

impl Machine for FrameMachine {
    fn fields(&self) -> Vec<FieldDef> {
        let mut out: Vec<FieldDef> = field_widths(self.isa.width())
            .iter()
            .zip(FIELD_NAMES)
            .map(|(&w, n)| FieldDef::new(n, w))
            .collect();
        out.push(FieldDef::new("phase", 1));
        out.push(FieldDef::new("ir", 8));
        out
    }

    /// `e = [rom byte, test]`; see the module documentation for the two cases.
    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        let s = State::<D::V>::from_fields(a[..FIELD_COUNT].to_vec()).map_err(|x| x.to_string())?;
        let (phase, ir) = (&a[FIELD_COUNT], &a[FIELD_COUNT + 1]);
        let zero = d.constant(8, 0);
        // Phase 0: a first byte. The ISA step of (s, byte) when it ends here; the frame when not.
        let full0 = self
            .isa
            .step_with(d, &s, &e[0], &zero, &e[1], None)
            .map_err(|x| x.to_string())?;
        let (_, second) = self.isa.fetch_addresses(d, &s).map_err(|x| x.to_string())?;
        let two = is_two_byte(d, self.rule, &e[0]);
        let live = d.not(&s.halted);
        let take = d.and(&two, &live);
        let mut frame: Vec<D::V> = s.fields().into_iter().cloned().collect();
        if self.fault != FrameFault::KeepsPc {
            frame[0] = second;
        }
        if self.fault == FrameFault::ClobbersAcc {
            frame[1] = d.constant(4, 0);
        }
        let step0: Vec<D::V> = full0.next.fields().into_iter().cloned().collect();
        // Phase 1: the second byte. The netlist's PC already points at it, so the ISA step runs
        // from `PC - 1` (the address of the first byte) with `ir` as the first byte.
        let one = d.constant(self.isa.width(), 1);
        let mut s1 = s.clone();
        s1.pc = d.sub(&s.pc, &one);
        let full1 = self
            .isa
            .step_with(d, &s1, ir, &e[0], &e[1], None)
            .map_err(|x| x.to_string())?;
        let step1: Vec<D::V> = full1.next.fields().into_iter().cloned().collect();
        let mut out: Vec<D::V> = Vec::with_capacity(FIELD_COUNT + 2);
        for k in 0..FIELD_COUNT {
            let p0 = d.mux(&take, &frame[k], &step0[k]);
            out.push(d.mux(phase, &step1[k], &p0));
        }
        let no = d.constant(1, 0);
        out.push(d.mux(phase, &no, &take));
        let load = d.mux(&take, &e[0], ir);
        out.push(d.mux(phase, ir, &load));
        Ok(out)
    }

    /// `Init_A`: the ISA reset state, `phase = 0`, `ir = 0`.
    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        let reset = State::<D::V>::reset(d, self.isa.width());
        let mut all = d.constant(1, 1);
        for (f, z) in a.iter().zip(reset.fields()) {
            let same = d.eq(f, z);
            all = d.and(&all, &same);
        }
        for f in &a[FIELD_COUNT..] {
            let z = d.constant(d.width(f), 0);
            let same = d.eq(f, &z);
            all = d.and(&all, &same);
        }
        Ok(all)
    }

    /// `e.b1 = i_1.rom`, `e.test = i_1.test`.
    fn ext<D: BvDomain>(
        &self,
        _d: &mut D,
        _k: usize,
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        Ok(vec![
            ins[0].inputs[PORT_ROM].clone(),
            ins[0].inputs[PORT_TEST].clone(),
        ])
    }

    /// One clock, always.
    fn done<D: BvDomain>(
        &self,
        d: &mut D,
        _k: usize,
        _a: &[D::V],
        _ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        Ok(d.constant(1, 1))
    }

    /// `[rom_addr, cy, halted, phase]` of the clock: the address pin **is** the PC flops (the
    /// second byte's address in phase 1), the others are flops too.
    fn obs<D: BvDomain>(
        &self,
        _d: &mut D,
        _k: usize,
        a: &[D::V],
        _ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        Ok(vec![
            a[0].clone(),
            a[2].clone(),
            a[FIELD_COUNT - 1].clone(),
            a[FIELD_COUNT].clone(),
        ])
    }
}

/// The abstraction map: the ISA fields as in `cpu_spec::abs_map`, plus `phase` and `ir`.
pub fn frame_abs(l: &TopLayout, rotation: [usize; 3]) -> AbsMap {
    let mut m = AbsMap::new().field("pc", &l.pc).field("acc", &l.acc);
    m = m.field("cy", &[l.cy]);
    for (r, bits) in l.regs.iter().enumerate() {
        m = m.field(FIELD_NAMES[3 + r], bits);
    }
    for (k, from) in rotation.iter().enumerate() {
        m = m.field(FIELD_NAMES[19 + k], &l.entries[*from]);
    }
    m.field("sp", &l.ptr)
        .field("halted", &[l.halted])
        .field("phase", &[l.phase])
        .field("ir", &l.ir)
}

/// `Boundary` of the frame claim: every state. The claim is about **one clock from any state**
/// (phase 0 or 1) that satisfies [`FrameInv`], so there is no boundary to restrict to.
#[derive(Clone, Copy, Debug)]
pub struct AnyPhase;

impl Pred for AnyPhase {
    fn eval<D: BvDomain>(&self, d: &mut D, _io: &SpecIo<D::V>) -> D::V {
        d.constant(1, 1)
    }
}

/// `Inv` of the frame claim: the stack pointer is not 3, **and** whenever the fetch phase is 1
/// the instruction register holds a first byte of a two-byte instruction and the machine is not
/// halted. The second half is what makes phase 1 mean "the second byte of a real two-byte
/// instruction": without it, `phase = 1` with `IR` a one-byte opcode is a state the ISA model
/// has no step for. It is inductive on this netlist (`.../frame/inv/stack-ptr` proves it): phase
/// becomes 1 only on a live first byte of `JCN FIM JUN JMS`, which is the byte loaded into `IR`.
#[derive(Clone, Copy, Debug)]
pub struct FrameInv {
    /// The two stack-pointer flops.
    pub ptr: [usize; 2],
    /// The phase flop.
    pub phase: usize,
    /// The `HALTED` flop.
    pub halted: usize,
    /// The instruction register flops, LSB first.
    pub ir: [usize; 8],
}

impl Pred for FrameInv {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let p0 = d.bit(&io.state, self.ptr[0]);
        let p1 = d.bit(&io.state, self.ptr[1]);
        let both = d.and(&p1, &p0);
        let ptr_ok = d.not(&both);
        let phase = d.bit(&io.state, self.phase);
        let halted = d.bit(&io.state, self.halted);
        let mut ir = d.bit(&io.state, self.ir[0]);
        for &flop in &self.ir[1..] {
            let b = d.bit(&io.state, flop);
            ir = d.concat(&b, &ir);
        }
        let two = is_two_byte(d, LengthRule::Correct, &ir);
        let live = d.not(&halted);
        let ok = d.and(&two, &live);
        let no_phase = d.not(&phase);
        let phase_ok = d.or(&no_phase, &ok);
        d.and(&ptr_ok, &phase_ok)
    }
}

/// Everything the frame claims of one width borrow besides [`CpuParts`].
pub struct FrameWidth {
    /// The one-clock specification machine.
    pub machine: FrameMachine,
    /// The invariant.
    pub inv: FrameInv,
}

/// The refinement of the frame claim at one width.
pub fn refinement<'a>(parts: &'a CpuParts, fw: &'a FrameWidth) -> Refinement<'a> {
    Refinement::new(&fw.machine, FRAME_SRC, 1)
        .abs(frame_abs(&parts.layout, ORACLE_FROM_KIT))
        .boundary("any-phase", &AnyPhase)
        .inv(&fw.inv)
        .rst(&CPU_RST)
        .observe_memory("rom_addr")
        .observe("cy")
        .observe("halted")
        .observe("phase")
        .ignore_output("dbg")
        .data_input("rom_data")
        .reset_input("rst")
        .control_input("test")
}

/// The machines and invariants of both widths.
pub struct FrameSpecs {
    /// `W = 8`.
    pub w8: FrameWidth,
    /// `W = 12`.
    pub w12: FrameWidth,
}

impl FrameSpecs {
    /// The healthy machines, over the layouts of `parts`.
    pub fn new(parts: [&CpuParts; 2]) -> Result<FrameSpecs, String> {
        let one = |p: &CpuParts| -> Result<FrameWidth, String> {
            let l = &p.layout;
            let ir: [usize; 8] = l.ir.clone().try_into().map_err(|_| "IR is not 8 flops")?;
            Ok(FrameWidth {
                machine: FrameMachine::new(l.w)?,
                inv: FrameInv {
                    ptr: l.ptr,
                    phase: l.phase,
                    halted: l.halted,
                    ir,
                },
            })
        };
        Ok(FrameSpecs {
            w8: one(parts[0])?,
            w12: one(parts[1])?,
        })
    }

    /// The refinements, in [`cpu::WIDTHS`] order.
    pub fn refinements<'a>(&'a self, parts: [&'a CpuParts; 2]) -> [Refinement<'a>; 2] {
        [
            refinement(parts[0], &self.w8),
            refinement(parts[1], &self.w12),
        ]
    }
}

/// The three claims of one width, in receipt order.
pub fn jobs_at<'a>(
    w: usize,
    net: &'a FlatNetlist,
    fw: &'a FrameWidth,
    r: &'a Refinement<'a>,
) -> Vec<Job<'a>> {
    let inv: Claim<'a> = Claim::invariant(&frame_inv_id(w), FRAME_SRC, &CPU_RST)
        .with_predicate(&fw.inv)
        .into();
    vec![
        Job { claim: inv, net },
        Job {
            claim: Claim::reset_second_form_of(&frame_reset_id(w), r),
            net,
        },
        Job {
            claim: Claim::refine(&frame_id(w), r, &frame_inv_id(w), &frame_reset_id(w)),
            net,
        },
    ]
}

/// The jobs: `W = 8`, then `W = 12`.
pub fn jobs<'a>(
    cpus: &'a Cpus,
    specs: &'a FrameSpecs,
    refs: &'a [Refinement<'a>; 2],
) -> Vec<Job<'a>> {
    let mut out = jobs_at(8, &cpus.w8, &specs.w8, &refs[0]);
    out.extend(jobs_at(12, &cpus.w12, &specs.w12, &refs[1]));
    out
}

/// Run every frame claim and render the receipt.
pub fn generate(
    cpus: &Cpus,
    parts: [&CpuParts; 2],
    specs: &FrameSpecs,
) -> Result<Generated, Failure> {
    let refs = specs.refinements(parts);
    let all = jobs(cpus, specs, &refs);
    let out = hw_proof::gen(crate::CHIP, &cpu::limits(), &all);
    drop(all);
    out
}

/// Regenerate everything and compare with `committed` byte for byte.
pub fn check_bytes(
    cpus: &Cpus,
    parts: [&CpuParts; 2],
    specs: &FrameSpecs,
    committed: &[u8],
) -> Result<Generated, Failure> {
    let Ok(text) = std::str::from_utf8(committed) else {
        return Err(Failure::finding(
            hw_proof::Code::Hw09,
            "the committed receipt is not UTF-8 text, so it cannot be the receipt this program writes",
        ));
    };
    let refs = specs.refinements(parts);
    let all = jobs(cpus, specs, &refs);
    let out = hw_proof::check(crate::CHIP, &cpu::limits(), &all, text);
    drop(all);
    out
}
