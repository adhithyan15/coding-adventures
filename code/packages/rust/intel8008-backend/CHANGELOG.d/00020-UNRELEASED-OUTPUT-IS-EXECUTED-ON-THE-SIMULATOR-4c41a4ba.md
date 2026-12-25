## Unreleased — output is executed on the simulator

* `tests/runs_on_simulator.rs` lowers small IIR programs, runs the bytes on
  `intel8008-simulator` and compares the result with `vm-core` (#22983).
* Arithmetic, branches, loops and calls are not lowered; the tests pin that
  they are refused.
