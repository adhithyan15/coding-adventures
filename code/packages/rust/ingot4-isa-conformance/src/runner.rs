//! Run vectors on the machines and report every disagreement with the vector's expected state.
//!
//! The expected state is the vector's, never a machine's: a machine that disagrees is reported
//! as a [`Failure`] naming the machine, the vector, the spec line it cites and the fields that
//! differ.  Nothing here "fixes" an expected value to match an implementation.

use crate::machine::{GateMachine, Machine, ModelMachine, NetMachine, Outcome, SimMachine};
use crate::vector::{Vector, Who};
use cpu_lockstep::ArchState;
use ingot4_isa::concrete::Case;

/// All four machines, built once and reused across vectors.
#[derive(Default)]
pub struct Machines {
    model: ModelMachine,
    sim: SimMachine,
    gate: GateMachine,
    net: NetMachine,
}

impl Machines {
    /// Build the machines (the netlists are built lazily on first use).
    pub fn new() -> Self {
        Self::default()
    }

    /// The machines with the two 4004 oracles *not* normalised to `W` bits (PF46d 10.1): their
    /// raw 12-bit answers, to see which agreements exist only because of the mask.
    pub fn unmasked() -> Self {
        Machines {
            sim: SimMachine::unmasked(),
            gate: GateMachine::unmasked(),
            ..Self::default()
        }
    }

    /// The machines with the model replaced by one that has `defect` (the test of the test).
    pub fn with_defective_model(defect: ingot4_isa::Defect) -> Self {
        Machines {
            model: ModelMachine::with_defect(defect),
            ..Self::default()
        }
    }

    /// The machine named `who`.
    pub fn get(&mut self, who: Who) -> &mut dyn Machine {
        match who {
            Who::Model => &mut self.model,
            Who::Sim => &mut self.sim,
            Who::Gate => &mut self.gate,
            Who::Net => &mut self.net,
        }
    }
}

/// One disagreement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The vector id.
    pub vector: String,
    /// The machine that disagreed.
    pub who: Who,
    /// What differed, with the spec line the expectation came from.
    pub detail: String,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}: {}", self.who.word(), self.vector, self.detail)
    }
}

/// The names of the fields of two states that differ, with `expected` and `got`.
pub fn diff(expected: &ArchState, got: &ArchState) -> Vec<String> {
    let mut out = Vec::new();
    let mut cmp = |name: String, e: u32, g: u32| {
        if e != g {
            out.push(format!("{name}: expected {e:#x}, got {g:#x}"));
        }
    };
    cmp("pc".into(), expected.pc.into(), got.pc.into());
    cmp("acc".into(), expected.acc.into(), got.acc.into());
    cmp("cy".into(), expected.carry.into(), got.carry.into());
    for i in 0..16 {
        cmp(format!("r{i}"), expected.regs[i].into(), got.regs[i].into());
    }
    cmp("sp".into(), expected.stack_ptr.into(), got.stack_ptr.into());
    for i in 0..3 {
        cmp(
            format!("s{i}"),
            expected.stack[i].into(),
            got.stack[i].into(),
        );
    }
    cmp("halted".into(), expected.halted.into(), got.halted.into());
    out
}

/// Run one vector on every machine in its `oracles` list.  A machine that refuses a case it
/// was asked to vote on is a failure too: the vector said it could.
pub fn run_vector(v: &Vector, machines: &mut Machines) -> Vec<Failure> {
    let case = Case {
        state: v.before,
        byte0: v.byte0,
        byte1: v.byte1,
        test: v.test,
    };
    let mut failures = Vec::new();
    for &who in &v.oracles {
        let fail = |detail: String| Failure {
            vector: v.id.clone(),
            who,
            detail: format!("{detail}  (spec: {})", v.spec),
        };
        match machines.get(who).run(v.width, &case, v.rom_len) {
            Outcome::Refused(why) => failures.push(fail(format!("refused the case: {why}"))),
            Outcome::Ran(run) => {
                let d = diff(&v.after, &run.next);
                if !d.is_empty() {
                    failures.push(fail(d.join("; ")));
                }
                if let Some(c) = run.consumed.filter(|c| *c != v.consumed) {
                    failures.push(fail(format!("consumed: expected {}, got {c}", v.consumed)));
                }
                if let (Some(want), Some(got)) = (v.clocks, run.clocks) {
                    if want != got {
                        failures.push(fail(format!("clocks: expected {want}, got {got}")));
                    }
                }
            }
        }
    }
    failures
}

/// What a machine that a vector does *not* list does with that vector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Excluded {
    /// It cannot take the case, for this reason.
    Refused(String),
    /// It runs the case and differs from the vector in these fields.
    Disagrees(Vec<String>),
    /// It runs the case and reproduces the vector: it could have voted.
    Agrees,
}

/// Run `v` on machine `who` (normally a machine `v` does not list) and say what happened.
/// Use [`Machines::unmasked`] so a 4004 oracle's answer is its own, not the masked one.
pub fn observe(v: &Vector, who: Who, machines: &mut Machines) -> Excluded {
    let case = Case {
        state: v.before,
        byte0: v.byte0,
        byte1: v.byte1,
        test: v.test,
    };
    match machines.get(who).run(v.width, &case, v.rom_len) {
        Outcome::Refused(why) => Excluded::Refused(why),
        Outcome::Ran(run) => {
            let mut d = diff(&v.after, &run.next);
            if let (Some(want), Some(got)) = (v.clocks, run.clocks) {
                if want != got {
                    d.push(format!("clocks: expected {want}, got {got}"));
                }
            }
            if d.is_empty() {
                Excluded::Agrees
            } else {
                Excluded::Disagrees(d)
            }
        }
    }
}

/// The result of running a whole list of vectors.
#[derive(Debug, Default)]
pub struct Report {
    /// Vectors run.
    pub vectors: usize,
    /// `(machine, state comparisons made)`, in [`Who::ALL`] order.
    pub votes: Vec<(Who, usize)>,
    /// Every disagreement.
    pub failures: Vec<Failure>,
}

/// Run every vector and count the votes each machine cast.
pub fn run_all(vectors: &[Vector], machines: &mut Machines) -> Report {
    let mut report = Report::default();
    for who in Who::ALL {
        let votes = vectors.iter().filter(|v| v.oracles.contains(&who)).count();
        report.votes.push((who, votes));
    }
    for v in vectors {
        report.vectors += 1;
        report.failures.extend(run_vector(v, machines));
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::parse;

    const ADD: &str = "vector ADD.t\n spec PF46 4.2 row 4\n rom 81\n before pc=0x100 acc=3 r1=4\n after pc=0x101 acc=7\n consumed 1\n clocks 1\n";

    fn vectors(text: &str) -> Vec<Vector> {
        parse("t", text).unwrap()
    }

    #[test]
    fn a_correct_vector_passes_everywhere() {
        let mut m = Machines::new();
        let report = run_all(&vectors(ADD), &mut m);
        assert!(report.failures.is_empty(), "{:?}", report.failures);
        assert_eq!(
            report.votes.iter().map(|v| v.1).collect::<Vec<_>>(),
            [1, 1, 1, 1]
        );
    }

    #[test]
    fn a_wrong_expectation_is_reported_for_every_machine_with_the_spec_line() {
        let text = ADD.replace("acc=7", "acc=8");
        let mut m = Machines::new();
        let f = run_all(&vectors(&text), &mut m).failures;
        assert_eq!(f.len(), 4, "{f:?}");
        assert!(f[0].to_string().contains("acc: expected 0x8, got 0x7"));
        assert!(f[0].to_string().contains("PF46 4.2 row 4"));
    }

    #[test]
    fn wrong_consumed_and_clocks_are_reported() {
        let text = ADD
            .replace("consumed 1", "consumed 2")
            .replace("clocks 1", "clocks 2");
        let mut m = Machines::new();
        let f = run_all(&vectors(&text), &mut m).failures;
        assert!(f.iter().any(|x| x.detail.contains("consumed: expected 2")));
        assert!(f.iter().any(|x| x.detail.contains("clocks: expected 2")));
    }

    #[test]
    fn a_machine_that_refuses_a_case_it_was_asked_to_vote_on_fails() {
        // sp = 3 is outside every outside machine's domain (the 4004 oracles reject it, the
        // netlist cannot reach it from reset), so listing them is a failure.
        let text = ADD.replace("before ", "before sp=3 ");
        let mut m = Machines::new();
        let f = run_all(&vectors(&text), &mut m).failures;
        assert!(f
            .iter()
            .any(|x| x.who == Who::Sim && x.detail.contains("refused")));
        assert!(f
            .iter()
            .any(|x| x.who == Who::Net && x.detail.contains("refused")));
    }

    #[test]
    fn a_model_with_a_broken_rule_fails_the_vector_that_exercises_it() {
        let mut m = Machines::with_defective_model(ingot4_isa::Defect::AddIgnoresCarry);
        let text = ADD
            .replace("before ", "before cy=1 ")
            .replace("acc=7", "acc=8");
        let f = run_all(&vectors(&text), &mut m).failures;
        assert_eq!(f.iter().filter(|x| x.who == Who::Model).count(), 1, "{f:?}");
    }

    #[test]
    fn an_excluded_machine_is_observed_as_refusing_disagreeing_or_agreeing() {
        let mut raw = Machines::unmasked();
        let v = &vectors(ADD)[0];
        assert_eq!(observe(v, Who::Sim, &mut raw), Excluded::Agrees);
        // At W=8 a 4004 oracle's raw PC runs on to 0x100 where the vector says 0.
        let wrap =
            "vector W.t\n spec s\n width 8\n rom 00\n before pc=0xFF\n after pc=0\n consumed 1\n";
        let v = &vectors(wrap)[0];
        for who in [Who::Sim, Who::Gate] {
            match observe(v, who, &mut raw) {
                Excluded::Disagrees(d) => assert!(d[0].starts_with("pc: expected 0x0"), "{d:?}"),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(observe(v, Who::Net, &mut raw), Excluded::Agrees);
        let halted =
            "vector H.t\n spec s\n rom 00\n before pc=1 halted=1\n after pc=1\n consumed 0\n";
        let v = &vectors(halted)[0];
        assert!(
            matches!(observe(v, Who::Sim, &mut raw), Excluded::Refused(w) if w.contains("halted"))
        );
        // A wrong `clocks` is a disagreement too.
        let bad = ADD.replace("clocks 1", "clocks 2");
        let v = &vectors(&bad)[0];
        assert!(matches!(
            observe(v, Who::Net, &mut raw),
            Excluded::Disagrees(_)
        ));
    }

    #[test]
    fn machines_are_addressable_by_name() {
        let mut m = Machines::new();
        for w in Who::ALL {
            assert_eq!(m.get(w).who(), w);
        }
    }
}
