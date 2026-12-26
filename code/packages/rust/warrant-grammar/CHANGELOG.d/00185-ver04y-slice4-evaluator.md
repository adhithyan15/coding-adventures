# VER04y slice 4: the evaluator runs `machine` documents

No version bump (still 0.9.0, unreleased).

**Added**
- `Evaluator::run_machine(machine, state, inputs)`: applies the machine's `step` once per
  input and returns the state after each step.
- `Evaluator::machine_init_holds(machine, state)`: asks the `init` predicate.
- `set<f>(r, e)` in the evaluator, for records and tuples, in the two hardware profiles.
- `CheckedMachine::records`, the field types of the records a machine's state and inputs
  mention.
- `DiagnosticCode::W0817` on the codegen side.
- `tests/machine_eval.rs`: the accumulator of VER04y 4.4 over all 2^10 states and inputs,
  traces, differentials against the ordinary model call and positional construction,
  malformed traces and budgets.

**Changed**
- A `profile machine` document is no longer refused by the evaluator. One that declares a
  `machine` or `refines` must pass `check_hardware` (default limits) before anything in it
  is evaluated, so a broken claim still never yields a pass. `refines` claims themselves
  are not run.
- `CodegenErrorKind::MachineNotChecked` now means "outside `profile machine`, or does not
  check"; its text is the checker's.

**Bounds**
- A run is one evaluation: work, depth and data budgets cover the whole trace. Host copies
  are capped at 64 MiB per step, 1 GiB per run, and 64 MiB for the returned states.
- State and inputs are type-checked before the first step; the walk follows the declared
  type, so a hostile value is never walked deeper than the type.
