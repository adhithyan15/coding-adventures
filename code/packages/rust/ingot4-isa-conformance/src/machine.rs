//! The four machines a vector is run on, behind one trait.
//!
//! | machine | what it is | how a state is put in |
//! |---|---|---|
//! | [`ModelMachine`] | `ingot4-isa`'s step function, the thing under test | it takes the state as an argument |
//! | [`SimMachine`] | `intel4004-simulator` (behavioural 4004) | its public fields are overwritten |
//! | [`GateMachine`] | `intel4004-gatelevel` (gates and flip-flops) | a snapshot is edited and restored |
//! | [`NetMachine`] | the Ingot-4 netlist on the HNL simulator (`ingot4_netlist::TopCpu`) | **no way in**: a short *driver program* executed by the netlist builds the state |
//!
//! The netlist can only be driven from reset by its ROM, so [`NetMachine`] runs a driver
//! program on it (`JUN`+`JMS` pairs for the return stack, `FIM`, `LDM`, `IAC`, `JUN`, and a
//! `HLT` for a halted start) that leaves it in the requested state, checks that it got there,
//! sets the `TEST` pin and steps the instruction under test.  Every instruction of the driver
//! program is executed by the netlist itself; only the *ROM image* is supplied per instruction
//! (the byte or two at the current `rom_addr`), which is what an external ROM is.  What the
//! netlist genuinely cannot be put in is [`Outcome::Refused`] with the reason (`sp = 3`: the
//! pointer value is unreachable from reset, PF46 6.4).
//!
//! After the driver, the netlist's instruction-register flop holds the first byte of the
//! driver's final `JUN` (`0x4X`), which lies outside [`ArchState`]; that residue is exercised
//! only by the whole-program tests, not by the per-vector comparison.
//!
//! None of the outside machines is asked about things PF46 / the step-model spec say they
//! cannot vote on: the two 4004 oracles reject undefined opcodes, tie `TEST` low, refuse to
//! step a halted machine and reject `sp = 3` ([`oracle_domain`]); they answer
//! [`Outcome::Refused`] and the vector's `oracles` line records why.

use crate::vector::Who;
use cpu_lockstep::ArchState;
use ingot4_isa::concrete::{step_one, Case};
use ingot4_isa::{Defect, Isa};
use ingot4_netlist::TopCpu;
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

/// The only two PC widths of the spec (PF46 5, 7.2): 12 architectural, 8 Tiny Tapeout.
/// Every public function that takes a `width` rejects anything else (a shift by a hostile
/// width would otherwise overflow or build a huge ROM image).
pub fn check_width(width: usize) -> Result<(), String> {
    if width == 8 || width == 12 {
        Ok(())
    } else {
        Err(format!("PC width {width} is not 8 or 12"))
    }
}

/// Mask `pc` and the stack slots to `width` bits: PF46d section 10.1 normalisation 1 ("`pc`
/// compared modulo `2^W`"), needed because the 4004 oracles are 12 bits wide whatever `W` is.
pub fn mask_to_width(mut s: ArchState, width: usize) -> Result<ArchState, String> {
    check_width(width)?;
    let m = ((1u32 << width) - 1) as u16;
    s.pc &= m;
    for slot in &mut s.stack {
        *slot &= m;
    }
    Ok(s)
}

/// Why the two 4004 oracles cannot take this case, if they cannot (PF46d 10.1 / 10.2 and the
/// step-model spec: these are differences of the *oracles*, not of the model).
pub fn oracle_domain(case: &Case, rom_len: usize) -> Option<String> {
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
        if let Err(why) = check_width(width) {
            return Outcome::Refused(why);
        }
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

/// A 4004 oracle's answer, masked to `width` unless `masking` is off.
fn finish(raw: ArchState, width: usize, masking: bool) -> Outcome {
    let next = if masking {
        match mask_to_width(raw, width) {
            Ok(s) => s,
            Err(why) => return Outcome::Refused(why),
        }
    } else {
        raw
    };
    Outcome::Ran(Run {
        next,
        consumed: None,
        clocks: None,
    })
}

// ---- the behavioural oracle --------------------------------------------------------------

/// `intel4004-simulator`, put in a state field by field.
///
/// Every case runs on a **freshly constructed** simulator: only the [`ArchState`] fields are
/// injected, so RAM, the RAM bank / register / character latches, the ports and the status
/// characters would otherwise leak from one vector into the next (a vote could then depend
/// on which vectors ran before it).
pub struct SimMachine {
    /// Apply [`mask_to_width`] to the answer (PF46d 10.1).  Off only to show which answers
    /// are right *only because of* the mask.
    masking: bool,
}

impl Default for SimMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl SimMachine {
    /// A fresh simulator with the full 4 KiB ROM.
    pub fn new() -> Self {
        SimMachine { masking: true }
    }

    /// The same machine without the PF46d 10.1 normalisation: its raw 12-bit answer.
    pub fn unmasked() -> Self {
        SimMachine { masking: false }
    }
}

impl Machine for SimMachine {
    fn who(&self) -> Who {
        Who::Sim
    }

    fn run(&mut self, width: usize, case: &Case, rom_len: usize) -> Outcome {
        if let Err(why) = check_width(width) {
            return Outcome::Refused(why);
        }
        if let Some(why) = oracle_domain(case, rom_len) {
            return Outcome::Refused(why);
        }
        let mut sim = Intel4004Simulator::new(4096);
        let cpu = &mut sim;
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
        if let Err(e) = r {
            return Outcome::Refused(format!("{e:?}"));
        }
        let mut regs = [0u8; 16];
        regs.copy_from_slice(&cpu.registers);
        let raw = ArchState {
            acc: cpu.accumulator,
            carry: cpu.carry,
            regs,
            pc: cpu.pc as u16,
            stack: cpu.hw_stack,
            stack_ptr: cpu.stack_pointer as u8,
            halted: cpu.halted,
        };
        finish(raw, width, self.masking)
    }
}

// ---- the gate-level oracle ---------------------------------------------------------------

/// `intel4004-gatelevel`, restored from an edited snapshot.
pub struct GateMachine {
    cpu: Intel4004GateLevel,
    base: GateState,
    /// As for [`SimMachine`].
    masking: bool,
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
        GateMachine {
            cpu,
            base,
            masking: true,
        }
    }

    /// The same machine without the PF46d 10.1 normalisation: its raw 12-bit answer.
    pub fn unmasked() -> Self {
        GateMachine {
            masking: false,
            ..Self::new()
        }
    }
}

impl Machine for GateMachine {
    fn who(&self) -> Who {
        Who::Gate
    }

    fn run(&mut self, width: usize, case: &Case, rom_len: usize) -> Outcome {
        if let Err(why) = check_width(width) {
            return Outcome::Refused(why);
        }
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
        let raw = ArchState {
            acc: t.accumulator,
            carry: t.carry,
            regs,
            pc: t.pc,
            stack,
            stack_ptr: t.stack_pointer as u8,
            halted: t.halted,
        };
        finish(raw, width, self.masking)
    }
}

// ---- the netlist -------------------------------------------------------------------------

/// The Ingot-4 netlist (`ingot4_netlist::TopCpu`), put in a state by a driver program.
#[derive(Default)]
pub struct NetMachine {
    w8: Option<TopCpu>,
    w12: Option<TopCpu>,
}

impl NetMachine {
    /// No netlist is built until a width is first used (building one takes a moment).
    pub fn new() -> Self {
        Self::default()
    }
}

/// `JUN target`: PF46 section 4.2 row 11, `0100 AAAA | AAAA AAAA` (at W = 8 the netlist keeps
/// only the second byte).
fn jun(target: u16) -> Vec<u8> {
    vec![0x40 | ((target >> 8) & 0xF) as u8, (target & 0xFF) as u8]
}

/// `JMS 0`: PF46 section 4.2 row 12; pushes the address after its own second byte.
fn jms() -> Vec<u8> {
    vec![0x50, 0x00]
}

/// The instructions that take a freshly reset netlist to `case.state`, one `Vec<u8>` per
/// instruction (its one or two ROM bytes), or the reason the state cannot be reached.
///
/// ```text
///   return stack   for each push i:  JUN (r_i - 2) ; JMS 0      (JMS at r_i - 2 pushes r_i)
///   registers      FIM Pp,hi:lo      (every register pair that is not 0)
///   carry          LDM 15 ; IAC      (leaves ACC = 0, CY = 1)
///   accumulator    LDM acc           (only if acc != 0; LDM does not touch CY)
///   position       JUN pc            (or: JUN pc-1 ; HLT   for a halted start)
/// ```
///
/// The stack pointer counts pushes mod 3 and slot `i mod 3` receives push `i`, so a state
/// with pointer `k` and slots `s0 s1 s2` needs `N = k` pushes when the slots `k..3` are 0
/// (never written) and `N = k + 3` otherwise; the last push into each slot carries its value.
/// Only `sp = 3` is out of reach: the 2-bit pointer value 3 cannot be produced from reset
/// (PF46 6.4).
pub fn driver_program(width: usize, case: &Case) -> Result<Vec<Vec<u8>>, String> {
    check_width(width)?;
    let s = &case.state;
    if s.stack_ptr >= 3 {
        return Err("the stack pointer value 3 is unreachable from reset (PF46 6.4)".into());
    }
    let mask = (1u16 << width) - 1;
    let k = usize::from(s.stack_ptr);
    let pushes = if s.stack[k..].iter().all(|&v| v == 0) {
        k
    } else {
        k + 3
    };
    let mut code: Vec<Vec<u8>> = Vec::new();
    for i in 0..pushes {
        // Slot `i mod 3` is last written by push `i` iff no later push hits the same slot.
        let last = i + 3 >= pushes;
        let ret = if last { s.stack[i % 3] & mask } else { 0 };
        code.push(jun(ret.wrapping_sub(2) & mask));
        code.push(jms());
    }
    for p in 0..8usize {
        let (hi, lo) = (s.regs[2 * p], s.regs[2 * p + 1]);
        if hi | lo != 0 {
            code.push(vec![0x20 | (p as u8) << 1, hi << 4 | lo]);
        }
    }
    if s.carry {
        code.push(vec![0xDF]);
        code.push(vec![0xF2]);
    }
    if s.acc != 0 {
        code.push(vec![0xD0 | s.acc]);
    }
    if s.halted {
        code.push(jun(s.pc.wrapping_sub(1) & mask));
        code.push(vec![0x01]);
    } else {
        code.push(jun(s.pc));
    }
    Ok(code)
}

/// The netlist's architectural state as an [`ArchState`], stack in the oracle numbering
/// (PF46d section 10.1).
fn arch_state(cpu: &TopCpu) -> ArchState {
    let s = cpu.state();
    ArchState {
        acc: s.acc,
        carry: s.carry,
        regs: s.regs,
        pc: s.pc,
        stack: s.oracle_stack(),
        stack_ptr: s.stack_ptr,
        halted: s.halted,
    }
}

/// Execute one instruction whose bytes `bytes` are on `rom_addr` and the next address.
fn drive(cpu: &mut TopCpu, image: &mut [u8], bytes: &[u8]) -> Result<u8, String> {
    let show = |e: ingot4_netlist::TopError| e.to_string();
    let at = usize::try_from(cpu.rom_addr().map_err(show)?).map_err(|e| e.to_string())?;
    let mask = image.len() - 1;
    for (i, b) in bytes.iter().enumerate() {
        image[(at + i) & mask] = *b;
    }
    let r = cpu.retire(image).map_err(show);
    for i in 0..bytes.len() {
        image[(at + i) & mask] = 0;
    }
    let r = r?;
    if cpu.phase().map_err(show)? {
        return Err(format!(
            "no instruction boundary after {} clocks at {at:#05x}",
            r.clocks
        ));
    }
    Ok(r.clocks as u8)
}

impl NetMachine {
    /// Build the netlist for `width` on first use and return it.
    fn netlist(&mut self, width: usize) -> Result<&mut TopCpu, String> {
        let slot = if width == 8 {
            &mut self.w8
        } else {
            &mut self.w12
        };
        if slot.is_none() {
            let built =
                TopCpu::build(width).map_err(|e| format!("cannot build the netlist: {e}"))?;
            *slot = Some(built);
        }
        slot.as_mut().ok_or_else(|| "no netlist".to_string())
    }

    /// Reset, run the driver program, check the state, set `TEST`, step the instruction.
    fn execute(&mut self, width: usize, case: &Case) -> Result<Run, String> {
        let program = driver_program(width, case)?;
        let cpu = self.netlist(width)?;
        let show = |e: ingot4_netlist::TopError| e.to_string();
        let mut image = vec![0u8; 1usize << width];
        cpu.reset().map_err(show)?;
        for step in &program {
            let clocks = drive(cpu, &mut image, step)?;
            if usize::from(clocks) != step.len() {
                return Err(format!(
                    "driver instruction {step:02x?} took {clocks} clock(s), expected {}",
                    step.len()
                ));
            }
        }
        let built = arch_state(cpu);
        if built != case.state {
            return Err(format!(
                "the driver program did not build the state: got {built:?}, wanted {:?}",
                case.state
            ));
        }
        cpu.set_test(case.test).map_err(show)?;
        // The instruction under test, its second byte at `pc + 1` modulo 2^W.
        let mask = image.len() - 1;
        let pc = usize::from(case.state.pc);
        image[pc & mask] = case.byte0;
        image[(pc + 1) & mask] = case.byte1;
        let retired = cpu.retire(&image).map_err(show)?;
        if cpu.phase().map_err(show)? {
            return Err("no instruction boundary after the instruction under test".into());
        }
        Ok(Run {
            next: arch_state(cpu),
            consumed: None,
            clocks: Some(retired.clocks as u8),
        })
    }
}

impl Machine for NetMachine {
    fn who(&self) -> Who {
        Who::Net
    }

    fn run(&mut self, width: usize, case: &Case, _rom_len: usize) -> Outcome {
        match self.execute(width, case) {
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

    /// A state with everything the driver program has to build: stack contents, registers,
    /// carry and accumulator.
    fn busy() -> ArchState {
        let mut s = ArchState {
            pc: 0x100,
            acc: 3,
            carry: true,
            stack_ptr: 1,
            stack: [0x0AA, 0x0BB, 0],
            ..ArchState::default()
        };
        s.regs[5] = 9;
        s
    }

    #[test]
    fn a_driver_program_lists_the_instructions_that_build_the_state() {
        // Pointer 1 with slot 1 non-zero needs 1 + 3 = 4 pushes: slot 0 is written by push 0
        // and push 3 (last, value 0x0AA), slot 1 by push 1 (0x0BB), slot 2 by push 2.
        let prog = driver_program(12, &case(busy(), 0x81, 0, false)).unwrap();
        let jun = |t: u16| vec![0x40 | (t >> 8) as u8, t as u8];
        let mut want = vec![
            jun(0xFFE), // push 0: junk (return address 0)
            vec![0x50, 0],
            jun(0x0B9), // push 1: JMS at 0x0B9 pushes 0x0BB
            vec![0x50, 0],
            jun(0xFFE), // push 2: junk
            vec![0x50, 0],
            jun(0x0A8), // push 3: JMS at 0x0A8 pushes 0x0AA
            vec![0x50, 0],
        ];
        want.push(vec![0x24, 0x09]); // FIM P2: R5 is its low half
        want.push(vec![0xDF]);
        want.push(vec![0xF2]); // LDM 15 ; IAC : CY = 1, ACC = 0
        want.push(vec![0xD3]);
        want.push(jun(0x100));
        assert_eq!(prog, want);
        // A halted start ends with JUN pc-1 ; HLT.
        let mut h = busy();
        h.halted = true;
        let prog = driver_program(12, &case(h, 0, 0, false)).unwrap();
        assert_eq!(&prog[prog.len() - 2..], &[jun(0x0FF), vec![0x01]]);
        // The reset state needs nothing but the jump to pc 0.
        let prog = driver_program(8, &case(ArchState::default(), 0x14, 0x55, false)).unwrap();
        assert_eq!(prog, vec![vec![0x40, 0x00]]);
    }

    #[test]
    fn the_netlist_reaches_busy_halted_and_test_states_and_refuses_only_sp3() {
        let mut net = NetMachine::new();
        let mut h = busy();
        h.halted = true;
        for (st, test) in [(busy(), false), (busy(), true), (h, false)] {
            match net.run(12, &case(st, 0x00, 0, test), 1) {
                Outcome::Ran(r) => {
                    assert_eq!(r.clocks, Some(1));
                    // A NOP (or a halted tick) changes only the PC (and never the stack).
                    assert_eq!(r.next.stack, st.stack);
                }
                Outcome::Refused(why) => panic!("{why}"),
            }
        }
        let sp3 = ArchState {
            stack_ptr: 3,
            ..busy()
        };
        assert!(refused(net.run(12, &case(sp3, 0, 0, false), 1)).contains("unreachable"));
        // An undefined byte is a one-byte NOP on the netlist, not an error.
        let t = ArchState {
            pc: 0x100,
            ..ArchState::default()
        };
        match net.run(12, &case(t, 0x02, 0, false), 1) {
            Outcome::Ran(r) => assert_eq!(r.next.pc, 0x101),
            Outcome::Refused(why) => panic!("{why}"),
        }
        assert_eq!(net.who(), Who::Net);
    }

    #[test]
    fn every_machine_refuses_a_width_that_is_not_8_or_12() {
        let s = ArchState::default();
        let c = case(s, 0x00, 0, false);
        let mut model = ModelMachine::new();
        let mut sim = SimMachine::new();
        let mut gate = GateMachine::new();
        let mut net = NetMachine::new();
        for w in [0usize, 1, 9, 13, 16, 32, 64, usize::MAX] {
            for m in [
                &mut model as &mut dyn Machine,
                &mut sim,
                &mut gate,
                &mut net,
            ] {
                assert!(refused(m.run(w, &c, 1)).contains("not 8 or 12"), "w={w}");
            }
            assert!(mask_to_width(s, w).is_err());
            assert!(driver_program(w, &c).is_err());
        }
        assert!(check_width(8).is_ok() && check_width(12).is_ok());
    }

    #[test]
    fn an_unmasked_oracle_shows_its_12_bit_pc() {
        let s = ArchState {
            pc: 0xFF,
            ..ArchState::default()
        };
        let c = case(s, 0x00, 0, false);
        let (mut a, mut b) = (SimMachine::new(), SimMachine::unmasked());
        let (mut g, mut h) = (GateMachine::new(), GateMachine::unmasked());
        let pc = |o: Outcome| match o {
            Outcome::Ran(r) => r.next.pc,
            Outcome::Refused(w) => panic!("{w}"),
        };
        assert_eq!((pc(a.run(8, &c, 1)), pc(b.run(8, &c, 1))), (0, 0x100));
        assert_eq!((pc(g.run(8, &c, 1)), pc(h.run(8, &c, 1))), (0, 0x100));
    }

    #[test]
    fn masking_cuts_the_pc_and_the_slots_to_the_width() {
        let s = ArchState {
            pc: 0x123,
            stack: [0x1FF, 0x100, 0x0FF],
            ..ArchState::default()
        };
        let m = mask_to_width(s, 8).unwrap();
        assert_eq!((m.pc, m.stack), (0x23, [0xFF, 0x00, 0xFF]));
        assert_eq!(mask_to_width(s, 12), Ok(s));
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
