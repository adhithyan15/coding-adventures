//! Shared helpers for the property tests: a deterministic RNG, a rig that runs one instruction
//! on every machine that can take it, and "run a program from reset on all four machines".
#![allow(dead_code)]

use cpu_lockstep::adapters::{GateLevelOracle, SimulatorOracle};
use cpu_lockstep::{ArchState, Oracle};
use ingot4_isa::concrete::Case;
use ingot4_isa::{Defect, IsaOracle};
use ingot4_isa_conformance::machine::{
    oracle_domain, GateMachine, Machine, ModelMachine, Outcome, Run, SimMachine,
};
use ingot4_isa_conformance::spec_table::{parse_opcodes, PF46};
use ingot4_isa_conformance::vector::Who;
use ingot4_oracles::NetlistOracle;
use std::cell::Cell;
use std::sync::OnceLock;

thread_local! {
    /// The model rule to break in every [`Rig`] built on this thread (the test of the test).
    static DEFECT: Cell<Option<Defect>> = const { Cell::new(None) };
    /// Set while a property is expected to panic, so the panic message is not printed.
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// Run `property` with the model in every [`Rig`] built on this thread having `defect`
/// broken, and say whether the property failed (panicked).  A property that fails here is a
/// property that can see that broken rule.
pub fn property_fails_with(defect: Defect, property: fn()) -> bool {
    static HOOK: OnceLock<()> = OnceLock::new();
    HOOK.get_or_init(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !QUIET.with(Cell::get) {
                previous(info);
            }
        }));
    });
    DEFECT.with(|d| d.set(Some(defect)));
    QUIET.with(|q| q.set(true));
    let result = std::panic::catch_unwind(property);
    QUIET.with(|q| q.set(false));
    DEFECT.with(|d| d.set(None));
    result.is_err()
}

/// The first bytes the spec defines (PF46 4.2 and 4.3, parsed from the markdown).
pub fn spec_defined(byte: u8) -> bool {
    static DEFINED: OnceLock<[bool; 256]> = OnceLock::new();
    DEFINED.get_or_init(|| {
        let mut t = [false; 256];
        for op in parse_opcodes(PF46).expect("the spec table parses") {
            for b in op.first_bytes() {
                t[usize::from(b)] = true;
            }
        }
        t
    })[usize::from(byte)]
}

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
    /// Whether the 4004 oracles are consulted.  Off while a defect is injected: the model's
    /// own assertion is what the defect run needs, and the oracles are the slow part.
    pub oracles: bool,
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
    /// The model, broken in one rule if [`property_fails_with`] asked for that on this thread.
    pub fn new() -> Rig {
        let defect = DEFECT.with(Cell::get);
        let model = match defect {
            Some(d) => ModelMachine::with_defect(d),
            None => ModelMachine::new(),
        };
        Rig {
            oracles: defect.is_none(),
            model,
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

    /// The model and both 4004 oracles.  A 4004 oracle may refuse only what the spec says it
    /// cannot take: a case outside [`oracle_domain`] (TEST = 1, halted, sp = 3, a second byte
    /// past its ROM) or a first byte outside the spec's 163 defined ones.  Any other refusal
    /// or error from an oracle is a failure of the test, never silently dropped.
    pub fn all(&mut self, w: usize, st: &ArchState, b0: u8, b1: u8, test: bool) -> Answers {
        let case = Self::case(st, b0, b1, test);
        let model = self.model_only(w, st, b0, b1, test);
        let mut others = Vec::new();
        let expected_refusal = oracle_domain(&case, 2).is_some() || !spec_defined(b0);
        if !self.oracles {
            return Answers { model, others };
        }
        for (who, m) in [
            (Who::Sim, &mut self.sim as &mut dyn Machine),
            (Who::Gate, &mut self.gate),
        ] {
            match m.run(w, &case, 2) {
                Outcome::Ran(r) => others.push((who, r.next)),
                Outcome::Refused(why) => assert!(
                    expected_refusal,
                    "[{}] unexpected refusal of {b0:#04x} {b1:#04x} test={test} W={w}: {why}\n  before {st:?}",
                    who.word()
                ),
            }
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
