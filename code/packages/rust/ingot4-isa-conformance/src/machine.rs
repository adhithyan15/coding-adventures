//! The four machines a vector is run on, behind one trait.
//!
//! | machine | what it is | how a state is put in |
//! |---|---|---|
//! | [`ModelMachine`] | `ingot4-isa`'s step function, the thing under test | it takes the state as an argument |
//! | [`SimMachine`] | `intel4004-simulator` (behavioural 4004) | its public fields are overwritten |
//! | [`GateMachine`] | `intel4004-gatelevel` (gates and flip-flops) | a snapshot is edited and restored |
//! | [`NetMachine`] | the Ingot-4 netlist on the HNL simulator | **no way in**: a short *prologue* program builds the state |
//!
//! The netlist can only be driven from reset by its ROM, so [`NetMachine`] writes a prologue
//! (`JUN`, `FIM`, `LDM`, `IAC`, `JUN`) that leaves the machine in the requested state and then
//! steps the instruction under test.  Only states a prologue can reach are accepted (empty
//! stack, not halted, `TEST` low); anything else is [`Outcome::Refused`], and a vector that
//! needs such a state must say so in its `oracles` list.
//!
//! None of the three outside machines is asked about things PF46 / the step-model spec say they
//! cannot vote on (the 4004 oracles reject undefined opcodes and tie `TEST` low, ...); they
//! answer [`Outcome::Refused`] and the vector's `oracles` line records why.

use crate::vector::Who;
use cpu_lockstep::{ArchState, Oracle};
use ingot4_isa::concrete::{step_one, Case};
use ingot4_isa::{Defect, Isa};
use ingot4_oracles::NetlistOracle;
use intel4004_gatelevel::{GateState, Intel4004GateLevel};
use intel4004_simulator::Intel4004Simulator;

/// What one machine did with one case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    /// The state afterwards.
    pub next: ArchState,
    /// ROM bytes consumed, if the machine reports it.
    pub consumed: Option<u8>,
    /// Clocks taken, if the machine reports it.
    pub clocks: Option<u8>,
}

/// The answer to a case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It executed the instruction.
    Ran(Run),
    /// It cannot take this case (and says why).
    Refused(String),
}

/// A machine that can execute one instruction from an arbitrary starting state.
pub trait Machine {
    /// Which machine this is.
    fn who(&self) -> Who;
    /// Execute `case` at PC width `width` (8 or 12).  `rom_len` is how many ROM bytes the
    /// vector supplies (1 or 2): a one-byte instruction has no second byte to place.
    fn run(&mut self, width: usize, case: &Case, rom_len: usize) -> Outcome;
}

/// Mask `pc` and the stack slots to `width` bits: PF46d section 10.1 normalisation 1 ("`pc`
/// compared modulo `2^W`"), needed because the 4004 oracles are 12 bits wide whatever `W` is.
pub fn mask_to_width(mut s: ArchState, width: usize) -> ArchState {
    let m = ((1u32 << width) - 1) as u16;
    s.pc &= m;
    for slot in &mut s.stack {
        *slot &= m;
    }
    s
}

/// Why the two 4004 oracles cannot take this case, if they cannot.
fn oracle_domain(case: &Case, rom_len: usize) -> Option<String> {
    if case.test {
        return Some("the 4004 oracles hard-wire TEST low".into());
    }
    if case.state.halted {
        return Some("the 4004 oracles refuse to step a halted machine".into());
    }
    if case.state.stack_ptr >= 3 {
        return Some("the 4004 oracles reject a stack pointer of 3".into());
    }
    if rom_len == 2 && usize::from(case.state.pc) + 1 >= 4096 {
        return Some("a second byte would lie past the oracles' 4 KiB ROM".into());
    }
    None
}

// ---- the model ---------------------------------------------------------------------------

/// The `ingot4-isa` step model.
pub struct ModelMachine {
    isa8: Isa,
    isa12: Isa,
    defect: Option<Defect>,
}

impl Default for ModelMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl ModelMachine {
    /// Build the model at both widths.
    pub fn new() -> Self {
        ModelMachine {
            isa8: Isa::new(8).expect("8 is a legal width"),
            isa12: Isa::new(12).expect("12 is a legal width"),
            defect: None,
        }
    }

    /// The model with one rule deliberately broken (`ingot4_isa::Defect`): the test of the
    /// test.  A vector suite that cannot tell this machine from the healthy one proves
    /// nothing about that rule.
    pub fn with_defect(defect: Defect) -> Self {
        ModelMachine {
            defect: Some(defect),
            ..Self::new()
        }
    }
}

impl Machine for ModelMachine {
    fn who(&self) -> Who {
        Who::Model
    }

    fn run(&mut self, width: usize, case: &Case, rom_len: usize) -> Outcome {
        let _ = rom_len;
        let isa = if width == 8 { &self.isa8 } else { &self.isa12 };
        match step_one(isa, case, self.defect) {
            Ok(o) => Outcome::Ran(Run {
                next: o.next,
                consumed: Some(o.consumed),
                clocks: Some(o.clocks),
            }),
            Err(e) => Outcome::Refused(format!("{e:?}")),
        }
    }
}

// ---- the behavioural oracle --------------------------------------------------------------

/// `intel4004-simulator`, put in a state field by field.
pub struct SimMachine {
    cpu: Intel4004Simulator,
}

impl Default for SimMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl SimMachine {
    /// A fresh simulator with the full 4 KiB ROM.
    pub fn new() -> Self {
        SimMachine {
            cpu: Intel4004Simulator::new(4096),
        }
    }
}

impl Machine for SimMachine {
    fn who(&self) -> Who {
        Who::Sim
    }

    fn run(&mut self, width: usize, case: &Case, rom_len: usize) -> Outcome {
        if let Some(why) = oracle_domain(case, rom_len) {
            return Outcome::Refused(why);
        }
        let cpu = &mut self.cpu;
        let s = &case.state;
        cpu.accumulator = s.acc;
        cpu.registers.copy_from_slice(&s.regs);
        cpu.carry = s.carry;
        cpu.pc = usize::from(s.pc);
        cpu.halted = false;
        cpu.hw_stack = s.stack;
        cpu.stack_pointer = usize::from(s.stack_ptr);
        let pc = cpu.pc;
        cpu.memory[pc] = case.byte0;
        if pc + 1 < 4096 {
            cpu.memory[pc + 1] = case.byte1;
        }
        let r = cpu.step();
        cpu.memory[pc] = 0;
        if pc + 1 < 4096 {
            cpu.memory[pc + 1] = 0;
        }
        if let Err(e) = r {
            return Outcome::Refused(format!("{e:?}"));
        }
        let mut regs = [0u8; 16];
        regs.copy_from_slice(&cpu.registers);
        Outcome::Ran(Run {
            next: mask_to_width(
                ArchState {
                    acc: cpu.accumulator,
                    carry: cpu.carry,
                    regs,
                    pc: cpu.pc as u16,
                    stack: cpu.hw_stack,
                    stack_ptr: cpu.stack_pointer as u8,
                    halted: cpu.halted,
                },
                width,
            ),
            consumed: None,
            clocks: None,
        })
    }
}

// ---- the gate-level oracle ---------------------------------------------------------------

/// `intel4004-gatelevel`, restored from an edited snapshot.
pub struct GateMachine {
    cpu: Intel4004GateLevel,
    base: GateState,
}

impl Default for GateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl GateMachine {
    /// A fresh gate-level machine.
    pub fn new() -> Self {
        let cpu = Intel4004GateLevel::new();
        let base = cpu.snapshot();
        GateMachine { cpu, base }
    }
}

impl Machine for GateMachine {
    fn who(&self) -> Who {
        Who::Gate
    }

    fn run(&mut self, width: usize, case: &Case, rom_len: usize) -> Outcome {
        if let Some(why) = oracle_domain(case, rom_len) {
            return Outcome::Refused(why);
        }
        let s = &case.state;
        let mut g = self.base.clone();
        g.accumulator = s.acc;
        g.registers = s.regs.to_vec();
        g.carry = s.carry;
        g.pc = s.pc;
        g.halted = false;
        g.hw_stack = s.stack.to_vec();
        g.stack_pointer = usize::from(s.stack_ptr);
        let pc = usize::from(s.pc);
        g.rom[pc] = case.byte0;
        if pc + 1 < 4096 {
            g.rom[pc + 1] = case.byte1;
        }
        let stepped = self.cpu.restore(&g).and_then(|()| self.cpu.step());
        if let Err(e) = stepped {
            return Outcome::Refused(format!("{e:?}"));
        }
        let t = self.cpu.snapshot();
        let mut regs = [0u8; 16];
        regs.copy_from_slice(&t.registers);
        let mut stack = [0u16; 3];
        stack.copy_from_slice(&t.hw_stack);
        Outcome::Ran(Run {
            next: mask_to_width(
                ArchState {
                    acc: t.accumulator,
                    carry: t.carry,
                    regs,
                    pc: t.pc,
                    stack,
                    stack_ptr: t.stack_pointer as u8,
                    halted: t.halted,
                },
                width,
            ),
            consumed: None,
            clocks: None,
        })
    }
}

// ---- the netlist -------------------------------------------------------------------------

/// The Ingot-4 netlist, put in a state by a prologue program.
#[derive(Default)]
pub struct NetMachine {
    w8: Option<NetlistOracle>,
    w12: Option<NetlistOracle>,
}

impl NetMachine {
    /// No netlist is built until a width is first used (building one takes a moment).
    pub fn new() -> Self {
        Self::default()
    }
}

/// The longest prologue: eight `FIM` (16 bytes), `LDM 15`, `IAC`, `LDM a` and the final `JUN`.
const PROLOGUE_MAX: usize = 16 + 2 + 2 + 2;

/// `JUN target` for PC width `width`: PF46 section 4.2 row 11, `0100 AAAA | AAAA AAAA`.
fn jun(target: u16) -> [u8; 2] {
    [0x40 | ((target >> 8) & 0xF) as u8, (target & 0xFF) as u8]
}

/// The ROM image that makes a freshly reset netlist reach `case.state` and then stand at
/// `case.state.pc` with the instruction bytes in place, or the reason it cannot.
///
/// ```text
///   0:  JUN P                    (skipped when the state is the reset state and pc = 0)
///   P:  FIM Pp,..  (every register pair that is not 0)
///       LDM 15 ; IAC             (only if CY = 1: leaves ACC = 0, CY = 1)
///       LDM acc                  (only if acc != 0; LDM does not touch CY)
///       JUN pc
///  pc:  byte0 byte1              (the instruction under test)
/// ```
pub fn prologue(width: usize, case: &Case, rom_len: usize) -> Result<Vec<u8>, String> {
    let s = &case.state;
    if s.halted {
        return Err("a prologue cannot reach a halted machine".into());
    }
    if case.test {
        return Err("the netlist oracle adapter ties TEST low".into());
    }
    if s.stack_ptr != 0 || s.stack != [0; 3] {
        return Err("a prologue leaves the stack empty".into());
    }
    let size = 1usize << width;
    let pc = usize::from(s.pc);
    let mut rom = vec![0u8; size];
    let reset = ArchState::default();
    if *s == reset {
        rom[0] = case.byte0;
        rom[1] = case.byte1;
        return Ok(rom);
    }
    if pc < 2 || pc + rom_len > size {
        return Err("pc must leave room for the entry JUN and the instruction bytes".into());
    }
    let start = [0x02usize, 0x40, 0x80, 0xC0]
        .into_iter()
        .find(|p| p + PROLOGUE_MAX <= size && (*p + PROLOGUE_MAX <= pc || pc + rom_len <= *p))
        .ok_or("no room for a prologue beside the instruction")?;
    let mut code: Vec<u8> = Vec::new();
    for p in 0..8usize {
        let (hi, lo) = (s.regs[2 * p], s.regs[2 * p + 1]);
        if hi | lo != 0 {
            code.extend([0x20 | (p as u8) << 1, hi << 4 | lo]);
        }
    }
    if s.carry {
        code.extend([0xDF, 0xF2]);
    }
    if s.acc != 0 {
        code.push(0xD0 | s.acc);
    }
    code.extend(jun(s.pc));
    rom[0..2].copy_from_slice(&jun(start as u16));
    rom[start..start + code.len()].copy_from_slice(&code);
    rom[pc] = case.byte0;
    if rom_len == 2 {
        rom[pc + 1] = case.byte1;
    }
    Ok(rom)
}

impl NetMachine {
    /// Build the netlist for `width` on first use and return it.
    fn netlist(&mut self, width: usize) -> Result<&mut NetlistOracle, String> {
        let slot = if width == 8 {
            &mut self.w8
        } else {
            &mut self.w12
        };
        if slot.is_none() {
            let built =
                NetlistOracle::new(width).map_err(|e| format!("cannot build the netlist: {e}"))?;
            *slot = Some(built);
        }
        slot.as_mut().ok_or_else(|| "no netlist".to_string())
    }

    /// Reset, load the prologue image, run to the instruction under test, step it.
    fn execute(&mut self, width: usize, case: &Case, rom_len: usize) -> Result<Run, String> {
        let rom = prologue(width, case, rom_len)?;
        let net = self.netlist(width)?;
        let show = |e: cpu_lockstep::OracleError| e.to_string();
        net.reset();
        net.load(&rom).map_err(show)?;
        // Run the prologue: it ends with the program counter on the instruction under test.
        for _ in 0..=PROLOGUE_MAX {
            let s = net.state().map_err(show)?;
            if s.pc == case.state.pc && s.regs == case.state.regs {
                break;
            }
            net.step().map_err(show)?;
        }
        let built = net.state().map_err(show)?;
        if built != case.state {
            return Err(format!(
                "the prologue did not build the state: got {built:?}, wanted {:?}",
                case.state
            ));
        }
        let before = net.clocks();
        net.step().map_err(show)?;
        Ok(Run {
            next: net.state().map_err(show)?,
            consumed: None,
            clocks: Some((net.clocks() - before) as u8),
        })
    }
}

impl Machine for NetMachine {
    fn who(&self) -> Who {
        Who::Net
    }

    fn run(&mut self, width: usize, case: &Case, rom_len: usize) -> Outcome {
        match self.execute(width, case, rom_len) {
            Ok(run) => Outcome::Ran(run),
            Err(why) => Outcome::Refused(why),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::Failure;
    use crate::vector::ParseError;

    fn case(state: ArchState, byte0: u8, byte1: u8, test: bool) -> Case {
        Case {
            state,
            byte0,
            byte1,
            test,
        }
    }

    fn refused(o: Outcome) -> String {
        match o {
            Outcome::Refused(why) => why,
            Outcome::Ran(r) => panic!("expected a refusal, got {r:?}"),
        }
    }

    #[test]
    fn the_4004_oracles_refuse_what_is_outside_their_domain_and_say_why() {
        let base = ArchState {
            pc: 0x100,
            ..ArchState::default()
        };
        let halted = ArchState {
            halted: true,
            ..base
        };
        let sp3 = ArchState {
            stack_ptr: 3,
            ..base
        };
        let top = ArchState { pc: 0xFFF, ..base };
        let (mut sim, mut gate) = (SimMachine::default(), GateMachine::default());
        for m in [&mut sim as &mut dyn Machine, &mut gate] {
            assert!(refused(m.run(12, &case(base, 0x00, 0, true), 1)).contains("TEST"));
            assert!(refused(m.run(12, &case(halted, 0x00, 0, false), 1)).contains("halted"));
            assert!(refused(m.run(12, &case(sp3, 0x00, 0, false), 1)).contains("pointer"));
            assert!(refused(m.run(12, &case(top, 0x40, 0, false), 2)).contains("4 KiB"));
            // A one-byte instruction at the very last address is fine.
            assert!(matches!(
                m.run(12, &case(top, 0x00, 0, false), 1),
                Outcome::Ran(_)
            ));
        }
        assert_eq!((sim.who(), gate.who()), (Who::Sim, Who::Gate));
    }

    #[test]
    fn an_oracle_that_errors_is_reported_as_a_refusal() {
        // 0x02 is no 4004 opcode: both oracles error rather than execute it.
        let s = ArchState::default();
        let mut sim = SimMachine::new();
        let mut gate = GateMachine::new();
        assert!(!refused(sim.run(12, &case(s, 0x02, 0, false), 1)).is_empty());
        assert!(!refused(gate.run(12, &case(s, 0x02, 0, false), 1)).is_empty());
    }

    #[test]
    fn the_model_with_a_defect_differs_and_the_default_is_healthy() {
        let s = ArchState {
            carry: true,
            ..ArchState::default()
        };
        let c = case(s, 0x81, 0, false);
        let healthy = ModelMachine::default().run(12, &c, 1);
        let broken = ModelMachine::with_defect(Defect::AddIgnoresCarry).run(12, &c, 1);
        assert_ne!(healthy, broken);

        assert_eq!(ModelMachine::new().who(), Who::Model);
    }

    #[test]
    fn a_prologue_builds_exactly_the_state_or_says_why_not() {
        let base = ArchState {
            pc: 0x100,
            acc: 3,
            carry: true,
            ..ArchState::default()
        };
        let mut regs = base;
        regs.regs[5] = 9;
        // JUN 0x002 first; FIM P2,0x09 (R5 is its low half) ; LDM 15 ; IAC ; LDM 3 ; JUN 0x100 ; byte0 at pc.
        let rom = prologue(12, &case(regs, 0x81, 0, false), 1).unwrap();
        assert_eq!(&rom[0..2], &[0x40, 0x02]);
        assert_eq!(
            &rom[2..11],
            &[0x24, 0x09, 0xDF, 0xF2, 0xD3, 0x41, 0x00, 0, 0]
        );
        assert_eq!(rom[0x100], 0x81);
        // The reset state at pc 0 needs no prologue at all.
        let rom = prologue(8, &case(ArchState::default(), 0x14, 0x55, false), 2).unwrap();
        assert_eq!((rom[0], rom[1], rom.len()), (0x14, 0x55, 256));
        let mut bad = base;
        bad.halted = true;
        assert!(prologue(12, &case(bad, 0, 0, false), 1)
            .unwrap_err()
            .contains("halted"));
        assert!(prologue(12, &case(base, 0, 0, true), 1)
            .unwrap_err()
            .contains("TEST"));
        bad = base;
        bad.stack_ptr = 1;
        assert!(prologue(12, &case(bad, 0, 0, false), 1)
            .unwrap_err()
            .contains("stack"));
        bad = base;
        bad.pc = 1;
        assert!(prologue(12, &case(bad, 0, 0, false), 1)
            .unwrap_err()
            .contains("room"));
        bad.pc = 0xFF;
        assert!(prologue(8, &case(bad, 0, 0, false), 2)
            .unwrap_err()
            .contains("room"));
        // A prologue placed after the instruction when the instruction sits low.
        bad.pc = 0x02;
        let rom = prologue(12, &case(bad, 0x81, 0, false), 1).unwrap();
        assert_eq!(&rom[0..2], &[0x40, 0x40]);
    }

    #[test]
    fn the_netlist_refuses_what_a_prologue_cannot_build() {
        let mut net = NetMachine::new();
        let s = ArchState {
            pc: 0x100,
            halted: true,
            ..ArchState::default()
        };
        assert!(refused(net.run(12, &case(s, 0, 0, false), 1)).contains("halted"));
        // An undefined byte is an error from the netlist adapter, not a silent NOP.
        let t = ArchState {
            pc: 0x100,
            ..ArchState::default()
        };
        assert!(!refused(net.run(12, &case(t, 0x02, 0, false), 1)).is_empty());
        assert_eq!(net.who(), Who::Net);
    }

    #[test]
    fn masking_cuts_the_pc_and_the_slots_to_the_width() {
        let s = ArchState {
            pc: 0x123,
            stack: [0x1FF, 0x100, 0x0FF],
            ..ArchState::default()
        };
        let m = mask_to_width(s, 8);
        assert_eq!((m.pc, m.stack), (0x23, [0xFF, 0x00, 0xFF]));
        assert_eq!(mask_to_width(s, 12), s);
    }

    #[test]
    fn errors_and_failures_print_where_and_what() {
        let e = ParseError {
            file: "f.txt".into(),
            line: 7,
            message: "bad".into(),
        };
        assert_eq!(e.to_string(), "f.txt:7: bad");
        let f = Failure {
            vector: "ADD.x".into(),
            who: Who::Gate,
            detail: "acc differs".into(),
        };
        assert_eq!(f.to_string(), "[gate] ADD.x: acc differs");
    }
}
