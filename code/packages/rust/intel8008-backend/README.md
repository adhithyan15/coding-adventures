# intel8008-backend

Intel 8008 backend for `jit-core` / `aot-core`.  Phase 6 of the
historical-arch backend migration.  Minimal-viable port —
covers `const_*` + `ret_*` only.

## Execution tests

`tests/runs_on_simulator.rs` lowers IIR programs, runs the output on the
repository's Intel 8008 simulator and compares the result with `vm-core`. Only constants can be
checked this way today: arithmetic, branches, loops and calls are refused.

The target's row in `code/specs/iir-sim-targets.json` records this;
`code/scripts/iir-sim-verify.sh` checks it.
