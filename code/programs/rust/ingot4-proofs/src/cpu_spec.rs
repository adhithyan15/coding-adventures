//! # The whole CPU: one ISA step is one or two clocks of the netlist (VER18 5.6, 12.4)
//!
//! Every block claim in this program says "this block, alone, computes what PF46 says". None says
//! that the six blocks, **wired together**, run programs. This file states that: a `refine` claim
//! (`hw-proof`'s [`Refinement`]) between the Ingot-4 CPU netlist (`ingot4_netlist::build_top`) and
//! the ISA step model (`ingot4-isa`, issue #20805).
//!
//! ```text
//!   for every netlist state s with  Boundary(s)  and  Inv(s),
//!   and for ANY ROM contents and any TEST input  (two free ROM bytes and two TEST bits):
//!
//!       run the netlist 1 or 2 clocks         ==        one step of the ISA model
//!
//!       s --clock 1--> s_1 --clock 2--> s_2         abs(s) --step_A--> abs(s_c)
//!       (c = 1 for a one-byte instruction or a halted machine, c = 2 for a two-byte one)
//! ```
//!
//! ## The ingredients, as built here
//!
//! | VER18 5.6 | here |
//! |---|---|
//! | `A`, `step_A` | [`Ingot4Machine`]: the `ingot4_isa::Isa` step, wrapped as an `hw_proof::Machine` |
//! | `Boundary` | [`PhaseZero`]: the fetch-phase flop is 0 |
//! | `Inv` | [`PtrNotThreeAt`]: the stack pointer is never 3 (VER18 12.3), on this netlist |
//! | `abs` | [`abs_map`]: pure wiring, with the stack rotation below |
//! | `ext` | `[rom_1, 0, test_1]` at clock 1, `[rom_1, rom_2, test_2]` at clock 2 |
//! | `done_k` | `done_1 = halted OR length(b1) = 1`, `done_2 = true` |
//! | `obs_k` | `rom_addr` (a memory port) is `PC` at clock 1 and `PC + 1` at clock 2; `cy`, `halted` and `phase` (0 at clock 1, 1 at clock 2) are observed too |
//! | `Rst`, `Init_A` | the `rst` pin high; `Init_A` is the ISA model's own reset state (`State::reset`: every field 0) |
//!
//! ## The abstraction: wiring, with one rotation
//!
//! The ISA state is `PC, ACC, CY, R0..R15, stack0..2, sp, HALTED`. Each is a handful of flops
//! of the netlist, found **by name** in the flat netlist's symbol table ([`TopLayout`]): a
//! renamed flop is a refusal, not a silent mis-wiring. Nothing is computed: bit `b` of a field
//! is one flop, which is what lets the engine check that every flop is accounted for (VER18
//! 5.6, completeness).
//!
//! The one place the wiring is not "the flop of the same name" is the **return stack**. The
//! netlist's stack keeps its pointer *on the top entry* (a push increments the pointer, then
//! writes); the ISA model, like the 4004 oracles, keeps a *next-write* pointer (write, then
//! increment). The pointer's **value** is the same in both, but the slots are renumbered:
//!
//! ```text
//!   kit (netlist) slot   e0   e1   e2           oracle slot k  =  kit slot (k + 1) mod 3
//!   oracle (ISA) slot    s2   s0   s1           i.e.  stack0 = e1,  stack1 = e2,  stack2 = e0
//! ```
//!
//! (`topsim.rs`, `CpuState::oracle_stack`, says the same: `[stack[1], stack[2], stack[0]]`.)
//! A wrong rotation is a SAT result at the first `JMS` followed by a `BBL`; `tests/cpu.rs`
//! runs exactly that mutant.
//!
//! ## The instruction length
//!
//! `done_1` says whether the instruction ends at clock 1. That is a statement about the first
//! ROM byte, `b1`, and it is written here from PF46 section 4.2 on its own (the ISA crate has a
//! second table, `ingot4_isa::opcodes`, and a test requires the two to agree on all 256 bytes):
//!
//! ```text
//!   b1 = [ hi | lo ]      length 2:  hi = 1 (JCN)      hi = 4 (JUN)     hi = 5 (JMS)
//!                                    hi = 2 and lo even (FIM Pp)
//!                         length 1:  everything else, including SRC (hi = 2, lo odd) and
//!                                    every other unimplemented byte, which decodes as a NOP
//! ```
//!
//! A halted machine consumes no byte and spends one idle clock, so `done_1 = halted OR
//! length(b1) = 1`, and `done_2` is always true: `K = 2`.
//!
//! ## Why every ROM byte is a free input
//!
//! The ROM is outside the netlist (PF46 section 7.2): its byte is a primary input of the core,
//! one fresh free vector per clock. "For any ROM contents" is therefore a quantifier over the
//! two byte inputs; the answer is an over-approximation of any real ROM (VER18 5.6 ROM cut),
//! which is sound for UNSAT. The address the core drives is observed at both clocks (it is
//! mandatory): a core that fetched the wrong byte would otherwise pass for the bytes it was
//! handed.
//!
//! ## What is a don't-care, and what is not
//!
//! The instruction register `IR` is read only in fetch phase 1, so on a boundary state it is
//! irrelevant: the claim does not constrain it and nothing reads it. It is listed as a
//! **control** flop (a bit the specification does not see), and the don't-care set `D` stays
//! empty. What justifies this is **the refine row itself**: `IR` is a free variable on every
//! boundary state, so the row says the abstract result is the same for every `IR` there (a
//! stale `IR` read at a boundary is a SAT mutant, `tests/cpu.rs`). It is *not* the
//! second-form `reset` claim: that claim only reaches `Boundary`, `Inv` and `Init_A`, none of
//! which mentions `IR`, so it does not see `IR`'s reset value at all (flipping the reset value
//! of an `IR` flop leaves it, the invariant and the refinement UNSAT). PF46d section 7 says
//! `rst` clears **every** flop, `IR` included; that statement is the first-form `reset` claim
//! `gate/ingot4/cpu-w{w}/reset-all` ([`crate::cpu`]), which does see each of the flops.
//!
//! ## What the refinement does not look at: `dbg`
//!
//! The `dbg` pin is `halted ? R[rom_data[3:0]] : ACC`. While halted it reads the **same**
//! clock's `rom_data`, so its cone contains a data input of the clock it is observed at, which
//! a specification observation may not read (the ROM has zero latency, `obs_k` may read clocks
//! before `k` only). `dbg` stays `ignore_output` here and has its own combinational claim,
//! `gate/ingot4/cpu-w{w}/dbg`, on the netlist with its state cut ([`dbg_cut`]).
//!
//! ## What the model's mutants are for
//!
//! [`Ingot4Machine`] can carry one deliberate fault, either in the ISA step (an
//! `ingot4_isa::Defect`) or in the instruction-length rule ([`LengthRule`]). They exist for the
//! tests of the test (`tests/cpu.rs`): a refinement that does not notice them is not checking
//! the instruction it says it checks.

use hnl_flat::FlatNetlist;
use hw_proof::{AbsMap, BvDomain, FieldDef, Machine, Pred, Refinement, SpecIo};
use ingot4_isa::state::{field_widths, State, FIELD_COUNT, FIELD_NAMES};
use ingot4_isa::{Defect, Isa};

use crate::reset_spec::RstAt;

/// The ports of the CPU netlist, by index (checked against the netlist in [`TopLayout::of`]).
pub const PORT_RST: usize = 1;
/// The index of the `rom_data` input port.
pub const PORT_ROM: usize = 2;
/// The index of the `test` input port.
pub const PORT_TEST: usize = 3;

/// The `Rst` predicate of the CPU: the `rst` pin (port 1) is high.
pub const CPU_RST: RstAt = RstAt(PORT_RST);

/// Which kit entry feeds each ISA stack slot: `stack_k = e_{(k + 1) mod 3}` (module documentation).
pub const ORACLE_FROM_KIT: [usize; 3] = [1, 2, 0];

// ------------------------------------------------------------------------ layout --

/// Where every state bit of the CPU netlist is, found by name.
///
/// Every vector is LSB first and holds **flop numbers** (the raw `Q` of the engine's state
/// bit numbering).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopLayout {
    /// The PC width of the netlist (the width of `rom_addr`).
    pub w: usize,
    /// The program counter flops.
    pub pc: Vec<usize>,
    /// The accumulator flops.
    pub acc: Vec<usize>,
    /// The carry flop.
    pub cy: usize,
    /// `R0..R15`, four flops each.
    pub regs: Vec<Vec<usize>>,
    /// The stack entries **in the kit's numbering**: `entries[k]` is `e_k`.
    pub entries: Vec<Vec<usize>>,
    /// The two bits of the stack pointer.
    pub ptr: [usize; 2],
    /// The `HALTED` flop.
    pub halted: usize,
    /// The fetch-phase flop.
    pub phase: usize,
    /// The instruction register flops.
    pub ir: Vec<usize>,
    /// How many flops the netlist has.
    pub flops: usize,
}

impl TopLayout {
    /// Resolve every role of the CPU's state in `net` (a flattened `build_top(w)`), refusing
    /// the netlist if any name is missing or any port is not where the claim expects it.
    pub fn of(net: &FlatNetlist) -> Result<TopLayout, String> {
        let want_in = ["clk", "rst", "rom_data", "test"];
        let got: Vec<&str> = net.inputs.iter().map(|p| p.name.as_str()).collect();
        if got != want_in {
            return Err(format!(
                "the CPU's input ports are {got:?}, expected {want_in:?}"
            ));
        }
        let rom = &net.inputs[PORT_ROM];
        let test = &net.inputs[PORT_TEST];
        if rom.width != 8 || test.width != 1 || net.inputs[PORT_RST].width != 1 {
            return Err("rom_data must be 8 bits, rst and test one bit".to_string());
        }
        let w = net
            .outputs
            .iter()
            .find(|p| p.name == "rom_addr")
            .map(|p| p.bits.len())
            .ok_or("the CPU has no rom_addr port")?;
        let q0 = net.first_flop_id();
        let mut at = std::collections::HashMap::new();
        for s in &net.symbols {
            let k = u64::from(s.id)
                .checked_sub(q0)
                .filter(|&k| k < net.flops.len() as u64);
            if let Some(k) = k {
                at.insert((s.name.as_str(), s.bit), k as usize);
            }
        }
        let find = |name: &str, bit: u32| -> Result<usize, String> {
            at.get(&(name, bit))
                .copied()
                .ok_or_else(|| format!("the CPU has no flop named {name} bit {bit}"))
        };
        let bits = |name: &str, n: usize| -> Result<Vec<usize>, String> {
            (0..n).map(|b| find(name, b as u32)).collect()
        };
        let named = |prefix: &str, n: usize| -> Result<Vec<usize>, String> {
            (0..n).map(|b| find(&format!("{prefix}_{b}"), 0)).collect()
        };
        let regs = (0..16)
            .map(|r| named(&format!("u_regs_r{r}_q"), 4))
            .collect::<Result<Vec<_>, _>>()?;
        let entries = (0..3)
            .map(|k| named(&format!("u_stack_e{k}_q"), w))
            .collect::<Result<Vec<_>, _>>()?;
        let ptr_bits = bits("u_stack_ptr_0", 2)?;
        Ok(TopLayout {
            w,
            pc: bits("rom_addr", w)?,
            acc: bits("u_acc_acc_0", 4)?,
            cy: find("cy", 0)?,
            regs,
            entries,
            ptr: [ptr_bits[0], ptr_bits[1]],
            halted: find("halted", 0)?,
            phase: find("phase", 0)?,
            ir: named("ir_q", 8)?,
            flops: net.flops.len(),
        })
    }
}

/// The abstraction map of the claim (VER18 5.6): bit `b` of each ISA field is one flop, in the
/// order of [`FIELD_NAMES`]. `rotation[k]` names the kit entry that feeds ISA stack slot `k`
/// ([`ORACLE_FROM_KIT`] is the right one; a test passes a wrong one). The phase flop and `IR`
/// are control; nothing is a don't-care.
pub fn abs_map(l: &TopLayout, rotation: [usize; 3]) -> AbsMap {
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
        .control(&[l.phase])
        .control(&l.ir)
}

// ------------------------------------------------------------------- predicates --

/// `Boundary`: the fetch-phase flop is 0, so the next clock fetches a first byte.
#[derive(Clone, Copy, Debug)]
pub struct PhaseZero {
    /// The phase flop.
    pub phase: usize,
}

impl Pred for PhaseZero {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let p = d.bit(&io.state, self.phase);
        d.not(&p)
    }
}

/// `Inv`: the stack pointer is not 3 (VER18 12.3), over the CPU's own flops. The same
/// statement as `stack_inv::PtrNotThree`, which is about the stack module alone; the engine's
/// citation rule needs the invariant to be a claim **about this netlist**, so it is established
/// again here (`gate/ingot4/cpu-w8/inv/stack-ptr`).
#[derive(Clone, Copy, Debug)]
pub struct PtrNotThreeAt {
    /// The two pointer flops.
    pub ptr: [usize; 2],
}

impl Pred for PtrNotThreeAt {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let p0 = d.bit(&io.state, self.ptr[0]);
        let p1 = d.bit(&io.state, self.ptr[1]);
        let both = d.and(&p1, &p0);
        d.not(&both)
    }
}

// ----------------------------------------------------------------------- length --

/// A deliberately wrong instruction-length rule, for the test of the test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LengthRule {
    /// PF46 section 4.2: `JCN`, `FIM` (even), `JUN` and `JMS` are two bytes.
    Correct,
    /// `JUN` is taken for a one-byte instruction.
    JunIsOneByte,
    /// `SRC` (`FIM`'s odd sibling, `0x21 ...`) is taken for a two-byte instruction.
    SrcIsTwoBytes,
    /// Every byte is a one-byte instruction.
    AlwaysOne,
}

/// `1` where `b1` is a first byte of a two-byte instruction, under `rule` (see the module
/// documentation for the table). `b1` is 8 bits.
pub fn is_two_byte<D: BvDomain>(d: &mut D, rule: LengthRule, b1: &D::V) -> D::V {
    let hi = d.slice(b1, 7, 4);
    let lo0 = d.bit(b1, 0);
    let is = |d: &mut D, k: u128| {
        let c = d.constant(4, k);
        d.eq(&hi, &c)
    };
    let jcn = is(d, 0x1);
    let jun = is(d, 0x4);
    let jms = is(d, 0x5);
    let fim = {
        let r = is(d, 0x2);
        let even = d.not(&lo0);
        d.and(&r, &even)
    };
    match rule {
        LengthRule::Correct => {
            let a = d.or(&jcn, &fim);
            let b = d.or(&jun, &jms);
            d.or(&a, &b)
        }
        LengthRule::JunIsOneByte => {
            let a = d.or(&jcn, &fim);
            d.or(&a, &jms)
        }
        LengthRule::SrcIsTwoBytes => {
            let src = is(d, 0x2);
            let a = d.or(&jcn, &src);
            let b = d.or(&jun, &jms);
            d.or(&a, &b)
        }
        LengthRule::AlwaysOne => d.constant(1, 0),
    }
}

// ------------------------------------------------------------------------- init --

/// What `Init_A` says (VER18 5.3). The second form of the `reset` claim proves the reset image
/// satisfies it; the refinement and its reset claim must have been built from the same one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitRule {
    /// PF46 section 5: every field of the ISA state is 0.
    AllZero,
    /// A **weaker** statement the reset image also satisfies: only `PC = 0`. It is a wrong
    /// `Init_A` (the model's reset state has more to say) that the reset claim alone accepts, so
    /// the citation closure is what must refuse it (a test of the test).
    PcZeroOnly,
}

// ---------------------------------------------------------------------- machine --

/// The ISA model as an `hw_proof::Machine` (VER18 5.6): see the module documentation.
#[derive(Clone, Copy, Debug)]
pub struct Ingot4Machine {
    isa: Isa,
    defect: Option<Defect>,
    rule: LengthRule,
    init: InitRule,
}

/// The text the receipt's `spec` column hashes: this file.
pub const MACHINE_SRC: &str = include_str!("cpu_spec.rs");

impl Ingot4Machine {
    /// The healthy model at PC width `w` (8 to 12).
    pub fn new(w: usize) -> Result<Ingot4Machine, String> {
        Ok(Ingot4Machine {
            isa: Isa::new(w).map_err(|e| e.to_string())?,
            defect: None,
            rule: LengthRule::Correct,
            init: InitRule::AllZero,
        })
    }

    /// The same model with one ISA rule broken (a test of the test).
    pub fn with_defect(mut self, defect: Defect) -> Ingot4Machine {
        self.defect = Some(defect);
        self
    }

    /// The same model with a wrong length rule (a test of the test).
    pub fn with_length_rule(mut self, rule: LengthRule) -> Ingot4Machine {
        self.rule = rule;
        self
    }

    /// The same model with another `Init_A` (a test of the test).
    pub fn with_init_rule(mut self, init: InitRule) -> Ingot4Machine {
        self.init = init;
        self
    }

    fn state<D: BvDomain>(a: &[D::V]) -> Result<State<D::V>, String> {
        State::from_fields(a.to_vec()).map_err(|e| e.to_string())
    }
}

impl Machine for Ingot4Machine {
    fn fields(&self) -> Vec<FieldDef> {
        field_widths(self.isa.width())
            .iter()
            .zip(FIELD_NAMES)
            .map(|(&w, n)| FieldDef::new(n, w))
            .collect()
    }

    /// `e = [byte0, byte1, test]`; `step` is `Isa::step_with` and returns the 24 fields.
    fn step<D: BvDomain>(&self, d: &mut D, a: &[D::V], e: &[D::V]) -> Result<Vec<D::V>, String> {
        let s = Self::state::<D>(a)?;
        let r = self
            .isa
            .step_with(d, &s, &e[0], &e[1], &e[2], self.defect)
            .map_err(|x| x.to_string())?;
        let fields = r.next.fields();
        debug_assert_eq!(fields.len(), FIELD_COUNT);
        Ok(fields.into_iter().cloned().collect())
    }

    /// `Init_A`: the ISA model's own reset state (`State::reset`, PF46 section 5), field by
    /// field. It is derived from the model, not written a second time here.
    fn init<D: BvDomain>(&self, d: &mut D, a: &[D::V]) -> Result<D::V, String> {
        let reset = State::<D::V>::reset(d, self.isa.width());
        let want: Vec<D::V> = reset.fields().into_iter().cloned().collect();
        let n = match self.init {
            InitRule::AllZero => want.len(),
            InitRule::PcZeroOnly => 1,
        };
        let mut all = d.constant(1, 1);
        for (f, z) in a.iter().zip(&want).take(n) {
            let same = d.eq(f, z);
            all = d.and(&all, &same);
        }
        Ok(all)
    }

    /// `e.b1 = i_1.rom`; `e.b2 = i_2.rom` (0 at clock 1: no second byte exists yet);
    /// `e.test = i_k.test`, the pin as sampled at the executing clock.
    fn ext<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        let b1 = ins[0].inputs[PORT_ROM].clone();
        let b2 = if k == 1 {
            d.constant(8, 0)
        } else {
            ins[1].inputs[PORT_ROM].clone()
        };
        let test = ins[k - 1].inputs[PORT_TEST].clone();
        Ok(vec![b1, b2, test])
    }

    /// `done_1 = halted OR length(b1) = 1`; `done_2 = true`.
    fn done<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        ins: &[SpecIo<D::V>],
    ) -> Result<D::V, String> {
        if k >= 2 {
            return Ok(d.constant(1, 1));
        }
        let two = is_two_byte(d, self.rule, &ins[0].inputs[PORT_ROM]);
        let one = d.not(&two);
        let halted = &a[FIELD_COUNT - 1];
        Ok(d.or(halted, &one))
    }

    /// `[rom_addr, cy, halted, phase]`: the address is the fetch address of the clock (`PC`,
    /// then `PC + 1`); `cy` and `halted` are the pins, which a two-byte instruction's first
    /// clock leaves alone; `phase` is the fetch-phase pin: 0 at clock 1 (a boundary state), 1
    /// at clock 2 (the state after the first byte of a two-byte instruction, the only case in
    /// which a second clock is observed).
    fn obs<D: BvDomain>(
        &self,
        d: &mut D,
        k: usize,
        a: &[D::V],
        _ins: &[SpecIo<D::V>],
    ) -> Result<Vec<D::V>, String> {
        let s = Self::state::<D>(a)?;
        let (first, second) = self.isa.fetch_addresses(d, &s).map_err(|e| e.to_string())?;
        let addr = if k == 1 { first } else { second };
        let phase = d.constant(1, (k - 1) as u128);
        Ok(vec![addr, s.cy.clone(), s.halted.clone(), phase])
    }
}

/// Everything one `refine` claim of the CPU borrows, so a caller owns it in one place.
pub struct CpuParts {
    /// The layout of the netlist.
    pub layout: TopLayout,
    /// `Boundary`.
    pub phase0: PhaseZero,
    /// `Inv`.
    pub ptr: PtrNotThreeAt,
    /// The specification machine.
    pub machine: Ingot4Machine,
}

impl CpuParts {
    /// The parts for a flat CPU netlist `net` (PC width read from the netlist).
    pub fn new(net: &FlatNetlist) -> Result<CpuParts, String> {
        let layout = TopLayout::of(net)?;
        Ok(CpuParts {
            phase0: PhaseZero {
                phase: layout.phase,
            },
            ptr: PtrNotThreeAt { ptr: layout.ptr },
            machine: Ingot4Machine::new(layout.w)?,
            layout,
        })
    }

    /// The refinement of the claim: `K = 2`, the stack rotation of the kit.
    pub fn refinement(&self) -> Refinement<'_> {
        self.refinement_with(&self.machine, ORACLE_FROM_KIT)
    }

    /// The same claim with another machine and rotation (the tests of the test).
    pub fn refinement_with<'a>(
        &'a self,
        machine: &'a Ingot4Machine,
        rotation: [usize; 3],
    ) -> Refinement<'a> {
        Refinement::new(machine, MACHINE_SRC, 2)
            .abs(abs_map(&self.layout, rotation))
            .boundary("phase0", &self.phase0)
            .inv(&self.ptr)
            .rst(&CPU_RST)
            .observe_memory("rom_addr")
            .observe("cy")
            .observe("halted")
            .observe("phase")
            .ignore_output("dbg")
            .data_input("rom_data")
            // Every other input is classified: `rst` is the only pin `Rst` reads, and `test`
            // (the TEST pin a conditional jump samples) is a control input, held by no
            // assumption, so the claim covers both of its values.
            .reset_input("rst")
            .control_input("test")
    }
}
