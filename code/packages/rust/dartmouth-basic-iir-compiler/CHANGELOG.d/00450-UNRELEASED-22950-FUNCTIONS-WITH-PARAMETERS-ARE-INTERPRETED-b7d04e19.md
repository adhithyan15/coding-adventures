## Unreleased — #22950 — a function with parameters is interpreted

`BasicCirJit::run` ignores its arguments, so it leaves `Backend::binds_params`
at `false` and `JITCore` no longer compiles a function that has parameters.
`tests/jit_params.rs` holds the differential test and its negative control.
