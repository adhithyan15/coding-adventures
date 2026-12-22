//! Shared helpers for the property tests: a deterministic RNG, a rig that runs one instruction
//! on every machine that can take it, and "run a program from reset on all four machines".
#![allow(dead_code)]

use cpu_lockstep::adapters::{GateLevelOracle, SimulatorOracle};
use cpu_lockstep::{ArchState, Oracle};
use ingot4_isa::concrete::Case;
use ingot4_isa::IsaOracle;
use ingot4_isa_conformance::machine::{
    GateMachine, Machine, ModelMachine, Outcome, Run, SimMachine,
};
use ingot4_isa_conformance::vector::Who;
use ingot4_oracles::NetlistOracle;

/// SplitMix64, seeded, so every run of every property is the same run.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// A reachable state (sp in 0..=2, not halted) at PC width `w`, from the RNG.
pub fn random_state(rng: &mut Rng, w: usize) -> ArchState {
    let m = (1u64 << w) - 1;
    let mut regs = [0u8; 16];
    for r in &mut regs {
        *r = rng.below(16) as u8;
    }
    ArchState {
        acc: rng.below(16) as u8,
        carry: rng.below(2) == 1,
        regs,
        pc: (rng.next() & m) as u16,
        stack: [
            (rng.next() & m) as u16,
            (rng.next() & m) as u16,
            (rng.next() & m) as u16,
        ],
        stack_ptr: rng.below(3) as u8,
        halted: false,
    }
}

/// The state with all sixteen registers distinct and recognisable, so a wrong register
/// index shows up as a wrong value.  `R[i] = (i * 7 + 3) mod 16` is a permutation of 0..16.
pub fn distinct_regs() -> [u8; 16] {
    let mut r = [0u8; 16];
    for (i, v) in r.iter_mut().enumerate() {
        *v = ((i * 7 + 3) % 16) as u8;
    }
    r
}

/// The answers of every machine that took a case.
pub struct Answers {
    pub model: Run,
    pub others: Vec<(Who, ArchState)>,
}

/// The model plus the two 4004 oracles; the oracles answer only inside their domain.
pub struct Rig {
    pub model: ModelMachine,
    pub sim: SimMachine,
    pub gate: GateMachine,
}

impl Default for Rig {
    fn default() -> Self {
        Rig::new()
    }
}

impl Rig {
    pub fn new() -> Rig {
        Rig {
            model: ModelMachine::new(),
            sim: SimMachine::new(),
            gate: GateMachine::new(),
        }
    }

    fn case(state: &ArchState, b0: u8, b1: u8, test: bool) -> Case {
        Case {
            state: *state,
            byte0: b0,
            byte1: b1,
            test,
        }
    }

    /// The model alone.  Panics if the model refuses (it must take every case it is given).
    pub fn model_only(&mut self, w: usize, st: &ArchState, b0: u8, b1: u8, test: bool) -> Run {
        match self.model.run(w, &Self::case(st, b0, b1, test), 2) {
            Outcome::Ran(r) => r,
            Outcome::Refused(why) => panic!("the model refused {b0:#04x}: {why}"),
        }
    }

    /// The model and, where they can take the case, both 4004 oracles.
    pub fn all(&mut self, w: usize, st: &ArchState, b0: u8, b1: u8, test: bool) -> Answers {
        let case = Self::case(st, b0, b1, test);
        let model = self.model_only(w, st, b0, b1, test);
        let mut others = Vec::new();
        if let Outcome::Ran(r) = self.sim.run(w, &case, 2) {
            others.push((Who::Sim, r.next));
        }
        if let Outcome::Ran(r) = self.gate.run(w, &case, 2) {
            others.push((Who::Gate, r.next));
        }
        Answers { model, others }
    }

    /// Assert that every machine that can take the case lands exactly on `expected`.
    /// `rule` names the spec sentence the expectation is taken from.
    pub fn expect(
        &mut self,
        w: usize,
        st: &ArchState,
        (b0, b1, test): (u8, u8, bool),
        expected: &ArchState,
        rule: &str,
    ) {
        let a = self.all(w, st, b0, b1, test);
        assert_eq!(
            &a.model.next, expected,
            "[model] {rule}\n  bytes {b0:#04x} {b1:#04x} test={test} W={w}\n  before {st:?}"
        );
        for (who, got) in a.others {
            assert_eq!(
                &got,
                expected,
                "[{}] {rule}\n  bytes {b0:#04x} {b1:#04x} test={test} W={w}\n  before {st:?}",
                who.word()
            );
        }
    }
}

/// A fresh state at `pc`, everything else at its reset value.
pub fn at(pc: u16) -> ArchState {
    ArchState {
        pc,
        ..ArchState::default()
    }
}

/// All four whole-program oracles, boxed with their names.
pub fn program_machines(w: usize) -> Vec<(&'static str, Box<dyn Oracle>)> {
    vec![
        ("model", Box::new(IsaOracle::new(w).unwrap())),
        ("sim", Box::new(SimulatorOracle::new())),
        ("gate", Box::new(GateLevelOracle::new())),
        ("net", Box::new(NetlistOracle::new(w).unwrap())),
    ]
}

/// Run `program` from reset for `steps` instructions on every machine, returning the state
/// after each step for each machine.
pub fn run_everywhere(
    w: usize,
    program: &[u8],
    steps: usize,
) -> Vec<(&'static str, Vec<ArchState>)> {
    let mut out = Vec::new();
    for (name, mut m) in program_machines(w) {
        m.reset();
        m.load(program).unwrap();
        let mut states = Vec::new();
        for i in 0..steps {
            m.step()
                .unwrap_or_else(|e| panic!("[{name}] step {i} of {program:02x?}: {e}"));
            states.push(m.state().unwrap());
        }
        out.push((name, states));
    }
    out
}
