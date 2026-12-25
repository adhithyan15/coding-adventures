# isolated-run

Run one named test case in a child process, on a thread with a stated stack
size and under a wall-clock limit, and get the result back as a value:

`Ok` · `TypedErr` · `Panicked` · `Aborted` · `TimedOut` · `LaunchFailed`

A stack overflow is an abort, not a panic. It kills the whole test binary, and
`catch_unwind` cannot see it. A hung thread cannot be stopped. In a child
process both become ordinary results. Specification:
[TF02](../../../specs/TF02-isolated-run.md).

**Dev-dependency only.** It starts processes and reads the clock. No shipped
library may link it. It has no dependencies of its own.

## Where it sits

The L0 harness (`test-bootstrap`, TF01) and its property and fuzz engines run
targets in process. This crate is what a test uses when the target might take
the process with it.

## Usage

```toml
[dev-dependencies]
isolated-run = { path = "../isolated-run" }
```

```rust,ignore
use isolated_run::{Case, Limits, Runner};

fn deep(input: &str) -> Result<String, String> {
    my_crate::parse(input).map(|_| String::new()).map_err(|e| e.to_string())
}
const CASES: &[Case] = &[Case::new("deep", deep)];

#[test]
fn child_entry() {
    isolated_run::child_entry(CASES);
}

#[test]
fn deep_input_is_contained() {
    // Run "deep" on a 1 MiB stack within 10 s: Ok or TypedErr, never a crash.
    Runner::for_test("child_entry")
        .unwrap()
        .assert_contained("deep", &"(".repeat(10_000), &Limits::default());
}
```

`for_test` takes the full name of the test that calls `child_entry` (for a test
inside a module, `module::child_entry`). A wrong name, or a wrong case name,
never passes.

Use `run` instead of `assert_contained` to look at the outcome:

```rust,ignore
let limits = Limits { stack_bytes: 256 << 10, ..Limits::default() };
let report = Runner::for_test("child_entry")?.run("deep", "((((", &limits);
assert!(matches!(report.outcome, isolated_run::Outcome::TypedErr(_)));
```

## Limits to know

- Case input is at most 32 KiB and a case result at most 64 KiB. A longer
  result is `Aborted`, not cut. Build large inputs inside the case from a small
  parameter such as a depth.
- The case's own output shares the pipe and counts against `output_cap`.
- Processes a case starts are not killed with it.
- Signals are reported on Unix only; elsewhere you get the exit code. The tests
  have been run on Linux.

## Tests

```bash
cargo test -p isolated-run
```
