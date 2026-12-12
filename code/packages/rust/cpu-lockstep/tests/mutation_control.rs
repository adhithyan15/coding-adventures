//! Mutation control: inject a fault, assert the harness reports it at the first
//! affected instruction.  This is the sabotage control for the lock-step harness:
//! a harness that cannot see a deliberately broken gate proves nothing.

mod common;
use common::{MiniCpu, ADD_PROGRAM, MUTANTS};
use cpu_lockstep::{
    mutation_sweep, run_lockstep, ArchState, GateMutable, LockstepError, Oracle, OracleError,
    Retired, Verdict, MAX_MUTANTS, MAX_SWEEP_STEPS,
};

#[test]
fn add_dropping_the_carry_is_caught_at_the_add_instruction() {
    let mut good = MiniCpu::new("reference");
    let mut bad = MiniCpu::new("faulty");
    bad.set_mutation(Some(0)).unwrap(); // ADD drops the carry out
    let v = run_lockstep(&mut [&mut good, &mut bad], &ADD_PROGRAM, 100).unwrap();
    let Verdict::Diverged(d) = v else {
        panic!("fault went unnoticed")
    };
    // CLC, LDM, XCH, LDM are steps 1-4; ADD is step 5, the first instruction a
    // carry fault can touch.
    assert_eq!(d.step, 5);
    assert_eq!(d.disagreeing, ["faulty"]);
    assert_eq!(d.fields.len(), 1);
    assert_eq!(d.fields[0].field, "carry");
    assert_eq!(d.fields[0].values, ["1", "0"]);
    assert_eq!(d.history[1].last.last().unwrap().mnemonic, "ADD");
}

#[test]
fn sweep_kills_the_reachable_mutants_and_reports_the_survivor() {
    let mut reference = MiniCpu::new("reference");
    let mut mutant = MiniCpu::new("netlist-mock");
    let out = mutation_sweep(&mut reference, &mut mutant, &ADD_PROGRAM, 100).unwrap();
    assert_eq!(out.len(), MUTANTS.len());
    // 0: carry out dropped -> ADD (step 5).
    assert_eq!(out[0].first_divergence_step, Some(5));
    // 1: carry-in ignored -> carry was cleared by CLC, so this program cannot see it.
    assert_eq!(out[1].first_divergence_step, None);
    // 2: XCH never writes ACC -> first XCH (step 3).
    assert_eq!(out[2].first_divergence_step, Some(3));
    // 3: LDM 15 -> the program never loads 15: a survivor, honestly reported.
    assert!(!out[3].killed());
    assert!(out[0].killed());
    assert_eq!(out[0].label, MUTANTS[0]);
    // The sweep leaves the design healthy.
    let v = run_lockstep(&mut [&mut reference, &mut mutant], &ADD_PROGRAM, 100).unwrap();
    assert!(matches!(v, Verdict::Agree(_)));
}

#[test]
fn an_out_of_range_mutant_is_an_error_not_a_panic() {
    let mut m = MiniCpu::new("m");
    assert!(m.set_mutation(Some(MUTANTS.len())).is_err());
    assert_eq!(m.mutation_label(MUTANTS.len()), None);
    assert!(m.set_mutation(None).is_ok());
}

#[test]
fn a_sweep_propagates_harness_errors_and_still_restores() {
    let mut reference = MiniCpu::new("reference");
    let mut mutant = MiniCpu::new("m");
    // Empty program: the very first lock-step run refuses.
    let e = mutation_sweep(&mut reference, &mut mutant, &[], 10).unwrap_err();
    assert_eq!(e, LockstepError::EmptyProgram);
    let v = run_lockstep(&mut [&mut reference, &mut mutant], &ADD_PROGRAM, 100).unwrap();
    assert!(matches!(v, Verdict::Agree(_)), "healthy design restored");
}

/// A mutant interface that misbehaves: `set_mutation` fails.
struct Broken(MiniCpu);
impl Oracle for Broken {
    fn name(&self) -> &str {
        "broken"
    }
    fn reset(&mut self) {
        self.0.reset()
    }
    fn load(&mut self, p: &[u8]) -> Result<(), cpu_lockstep::OracleError> {
        self.0.load(p)
    }
    fn step(&mut self) -> Result<cpu_lockstep::Retired, cpu_lockstep::OracleError> {
        self.0.step()
    }
    fn state(&self) -> Result<cpu_lockstep::ArchState, cpu_lockstep::OracleError> {
        self.0.state()
    }
}
impl GateMutable for Broken {
    fn mutation_count(&self) -> usize {
        1
    }
    fn mutation_label(&self, _: usize) -> Option<String> {
        None
    }
    fn set_mutation(&mut self, i: Option<usize>) -> Result<(), cpu_lockstep::OracleError> {
        match i {
            Some(_) => Err(cpu_lockstep::OracleError::new("cannot mutate")),
            None => Ok(()),
        }
    }
    fn active_mutation(&self) -> Option<usize> {
        None
    }
}

#[test]
fn a_mutation_hook_that_fails_is_reported_with_the_oracle_name() {
    let mut reference = MiniCpu::new("reference");
    let mut broken = Broken(MiniCpu::new("inner"));
    let e = mutation_sweep(&mut reference, &mut broken, &ADD_PROGRAM, 10).unwrap_err();
    assert!(matches!(e, LockstepError::State { ref oracle, .. } if oracle == "broken"));
}

/// A hook whose restore (`None`) fails after a successful sweep.
struct FailsRestore(MiniCpu, Option<usize>);
impl Oracle for FailsRestore {
    fn name(&self) -> &str {
        "fails-restore"
    }
    fn reset(&mut self) {
        self.0.reset()
    }
    fn load(&mut self, p: &[u8]) -> Result<(), cpu_lockstep::OracleError> {
        self.0.load(p)
    }
    fn step(&mut self) -> Result<cpu_lockstep::Retired, cpu_lockstep::OracleError> {
        self.0.step()
    }
    fn state(&self) -> Result<cpu_lockstep::ArchState, cpu_lockstep::OracleError> {
        self.0.state()
    }
}
impl GateMutable for FailsRestore {
    fn mutation_count(&self) -> usize {
        1
    }
    fn mutation_label(&self, _: usize) -> Option<String> {
        Some("only".into())
    }
    // The baseline `None` (nothing active yet) succeeds; restoring after a
    // mutant was switched on fails.
    fn set_mutation(&mut self, i: Option<usize>) -> Result<(), cpu_lockstep::OracleError> {
        match (i, self.1) {
            (None, Some(_)) => Err(cpu_lockstep::OracleError::new("restore failed")),
            _ => {
                self.1 = i;
                Ok(())
            }
        }
    }
    fn active_mutation(&self) -> Option<usize> {
        self.1
    }
}

#[test]
fn a_failed_restore_is_reported_not_swallowed() {
    let mut reference = MiniCpu::new("reference");
    let mut m = FailsRestore(MiniCpu::new("inner"), None);
    let e = mutation_sweep(&mut reference, &mut m, &ADD_PROGRAM, 10).unwrap_err();
    assert!(matches!(e, LockstepError::State { ref message, .. } if message == "restore failed"));
}

/// The reviewer's probe: a mutable oracle whose *healthy* design is already wrong
/// (it reports `acc = 1` from power-on).  Without a baseline run every mutant
/// would "diverge" and the sweep would report 100% kills.
struct HealthyButWrong(MiniCpu);
impl Oracle for HealthyButWrong {
    fn name(&self) -> &str {
        "healthy-but-wrong"
    }
    fn reset(&mut self) {
        self.0.reset()
    }
    fn load(&mut self, p: &[u8]) -> Result<(), OracleError> {
        self.0.load(p)
    }
    fn step(&mut self) -> Result<Retired, OracleError> {
        self.0.step()
    }
    fn state(&self) -> Result<ArchState, OracleError> {
        let mut s = self.0.state()?;
        s.acc = 1;
        Ok(s)
    }
}
impl GateMutable for HealthyButWrong {
    fn mutation_count(&self) -> usize {
        MUTANTS.len()
    }
    fn mutation_label(&self, i: usize) -> Option<String> {
        MUTANTS.get(i).map(|s| s.to_string())
    }
    fn set_mutation(&mut self, i: Option<usize>) -> Result<(), OracleError> {
        self.0.set_mutation(i)
    }
    fn active_mutation(&self) -> Option<usize> {
        self.0.active_mutation()
    }
}

#[test]
fn a_healthy_but_wrong_mutable_oracle_is_refused_with_baseline_diverged() {
    let mut reference = MiniCpu::new("reference");
    let mut wrong = HealthyButWrong(MiniCpu::new("inner"));
    let e = mutation_sweep(&mut reference, &mut wrong, &ADD_PROGRAM, 100).unwrap_err();
    // Step 0 is the power-on state, before any instruction: acc = 1 vs 0.
    assert_eq!(e, LockstepError::BaselineDiverged { step: 0 });
    assert!(e.to_string().contains("no mutant was run"));
    assert_eq!(wrong.active_mutation(), None, "design left healthy");
}

/// A mutable oracle whose `reset()` clears the mutation, violating the
/// [`GateMutable`] contract: every "mutant" run would be the healthy design.
struct ResetClears(MiniCpu);
impl Oracle for ResetClears {
    fn name(&self) -> &str {
        "reset-clears"
    }
    fn reset(&mut self) {
        self.0.reset();
        let _ = self.0.set_mutation(None); // the bug
    }
    fn load(&mut self, p: &[u8]) -> Result<(), OracleError> {
        self.0.load(p)
    }
    fn step(&mut self) -> Result<Retired, OracleError> {
        self.0.step()
    }
    fn state(&self) -> Result<ArchState, OracleError> {
        self.0.state()
    }
}
impl GateMutable for ResetClears {
    fn mutation_count(&self) -> usize {
        MUTANTS.len()
    }
    fn mutation_label(&self, i: usize) -> Option<String> {
        MUTANTS.get(i).map(|s| s.to_string())
    }
    fn set_mutation(&mut self, i: Option<usize>) -> Result<(), OracleError> {
        self.0.set_mutation(i)
    }
    fn active_mutation(&self) -> Option<usize> {
        self.0.active_mutation()
    }
}

#[test]
fn a_mutable_oracle_whose_reset_clears_the_mutation_is_detected() {
    let mut reference = MiniCpu::new("reference");
    let mut m = ResetClears(MiniCpu::new("inner"));
    let e = mutation_sweep(&mut reference, &mut m, &ADD_PROGRAM, 100).unwrap_err();
    assert_eq!(e, LockstepError::MutationLostOnReset { index: 0 });
    assert!(e.to_string().contains("reset"));
    assert_eq!(m.active_mutation(), None, "design left healthy");
}

/// A mutable oracle with a configurable number of (no-op) mutants.
struct Counted(MiniCpu, usize, Option<usize>);
impl Oracle for Counted {
    fn name(&self) -> &str {
        "counted"
    }
    fn reset(&mut self) {
        self.0.reset()
    }
    fn load(&mut self, p: &[u8]) -> Result<(), OracleError> {
        self.0.load(p)
    }
    fn step(&mut self) -> Result<Retired, OracleError> {
        self.0.step()
    }
    fn state(&self) -> Result<ArchState, OracleError> {
        self.0.state()
    }
}
impl GateMutable for Counted {
    fn mutation_count(&self) -> usize {
        self.1
    }
    fn mutation_label(&self, _: usize) -> Option<String> {
        None
    }
    fn set_mutation(&mut self, i: Option<usize>) -> Result<(), OracleError> {
        self.2 = i;
        Ok(())
    }
    fn active_mutation(&self) -> Option<usize> {
        self.2
    }
}

#[test]
fn the_mutant_count_bound_is_exact() {
    // One past the bound: refused before anything runs.
    let mut reference = MiniCpu::new("reference");
    let mut m = Counted(MiniCpu::new("inner"), MAX_MUTANTS + 1, None);
    let e = mutation_sweep(&mut reference, &mut m, &[0x01], 10).unwrap_err();
    assert_eq!(
        e,
        LockstepError::TooManyMutants {
            given: MAX_MUTANTS + 1,
            max: MAX_MUTANTS
        }
    );
    assert!(e.to_string().contains("exceeds the limit"));
    // Exactly at the bound: accepted, all survive (they are no-ops).
    let mut m = Counted(MiniCpu::new("inner"), MAX_MUTANTS, None);
    let out = mutation_sweep(&mut reference, &mut m, &[0x01], 10).unwrap();
    assert_eq!(out.len(), MAX_MUTANTS);
    assert!(out.iter().all(|o| !o.killed()));
}

#[test]
fn the_total_work_bound_is_exact() {
    // (mutants + 1) * max_steps may be at most MAX_SWEEP_STEPS.  With 999
    // mutants the sweep runs 1,000 times, so the largest accepted step bound is
    // MAX_SWEEP_STEPS / 1,000.  One step more is refused before any run.
    let mut reference = MiniCpu::new("reference");
    let per_run = MAX_SWEEP_STEPS / 1_000;
    let mut m = Counted(MiniCpu::new("inner"), 999, None);
    let e = mutation_sweep(&mut reference, &mut m, &[0x01], per_run + 1).unwrap_err();
    assert_eq!(
        e,
        LockstepError::SweepTooLarge {
            mutants: 999,
            max_steps: per_run + 1,
            max: MAX_SWEEP_STEPS
        }
    );
    assert!(e.to_string().contains("total steps"), "{e}");
    assert_eq!(m.2, None, "a refused sweep leaves the design healthy");
    // Exactly at the bound: accepted (the one-byte program halts at once).
    let mut m = Counted(MiniCpu::new("inner"), 999, None);
    let out = mutation_sweep(&mut reference, &mut m, &[0x01], per_run).unwrap();
    assert_eq!(out.len(), 999);
}

#[test]
fn hostile_the_largest_mutant_count_at_the_largest_step_bound_is_refused() {
    // The two per-factor caps alone would allow 10^11 steps.
    let mut reference = MiniCpu::new("reference");
    let mut m = Counted(MiniCpu::new("inner"), MAX_MUTANTS, None);
    let e = mutation_sweep(
        &mut reference,
        &mut m,
        &[0x01],
        cpu_lockstep::MAX_STEP_BOUND,
    )
    .unwrap_err();
    assert!(matches!(e, LockstepError::SweepTooLarge { .. }), "{e:?}");
}

/// A mutable oracle whose name and labels are hostile text, and whose
/// `set_mutation` can be told to fail.
/// The third field picks where `set_mutation` fails: `Fail::Never`, when a
/// mutant is applied, or when the healthy design is restored after one ran.
struct Hostile(MiniCpu, Option<usize>, Fail);
#[derive(Clone, Copy, PartialEq)]
enum Fail {
    Never,
    Apply,
    Restore,
}
const HOSTILE_NAME: &str = "evil\u{202E}\n\u{1b}[2Jname";
impl Oracle for Hostile {
    fn name(&self) -> &str {
        HOSTILE_NAME
    }
    fn reset(&mut self) {
        self.0.reset()
    }
    fn load(&mut self, p: &[u8]) -> Result<(), OracleError> {
        self.0.load(p)
    }
    fn step(&mut self) -> Result<Retired, OracleError> {
        self.0.step()
    }
    fn state(&self) -> Result<ArchState, OracleError> {
        self.0.state()
    }
}
impl GateMutable for Hostile {
    fn mutation_count(&self) -> usize {
        1
    }
    fn mutation_label(&self, _: usize) -> Option<String> {
        Some(format!(
            "stuck\u{2028}FORGED\u{1b}[31m{}",
            "x".repeat(10_000)
        ))
    }
    fn set_mutation(&mut self, i: Option<usize>) -> Result<(), OracleError> {
        let restoring = i.is_none() && self.1.is_some();
        if (self.2 == Fail::Apply && i.is_some()) || (self.2 == Fail::Restore && restoring) {
            return Err(OracleError("no".into()));
        }
        self.1 = i;
        Ok(())
    }
    fn active_mutation(&self) -> Option<usize> {
        self.1
    }
}

fn printable(text: &str) -> bool {
    text.chars().all(|c| c == ' ' || c.is_ascii_graphic())
}

#[test]
fn hostile_mutation_labels_are_sanitised_and_capped() {
    let mut reference = MiniCpu::new("reference");
    let mut m = Hostile(MiniCpu::new("inner"), None, Fail::Never);
    let out = mutation_sweep(&mut reference, &mut m, &[0x01], 10).unwrap();
    assert_eq!(out.len(), 1);
    assert!(printable(&out[0].label), "{:?}", out[0].label);
    assert!(
        out[0].label.starts_with("stuck FORGED"),
        "{:?}",
        out[0].label
    );
    assert!(out[0].label.len() <= 120);
}

#[test]
fn hostile_mutant_names_in_errors_are_sanitised() {
    let mut reference = MiniCpu::new("reference");
    let mut m = Hostile(MiniCpu::new("inner"), None, Fail::Apply);
    let e = mutation_sweep(&mut reference, &mut m, &[0x01], 10).unwrap_err();
    let LockstepError::State { oracle, .. } = &e else {
        panic!("{e:?}")
    };
    assert!(printable(oracle), "{oracle:?}");
    assert!(oracle.starts_with("evil"), "{oracle:?}");
    assert!(printable(&e.to_string()), "{e}");
    assert_eq!(m.1, None, "design left healthy");
}

#[test]
fn hostile_mutant_name_in_a_failed_restore_is_sanitised() {
    // Every mutant ran; putting the healthy design back fails.  That error
    // comes from a different line than the apply path and carries the name too.
    let mut reference = MiniCpu::new("reference");
    let mut m = Hostile(MiniCpu::new("inner"), None, Fail::Restore);
    let e = mutation_sweep(&mut reference, &mut m, &[0x01], 10).unwrap_err();
    let LockstepError::State { oracle, .. } = &e else {
        panic!("{e:?}")
    };
    assert!(printable(oracle), "{oracle:?}");
    assert!(oracle.starts_with("evil"), "{oracle:?}");
    assert!(printable(&e.to_string()), "{e}");
}
