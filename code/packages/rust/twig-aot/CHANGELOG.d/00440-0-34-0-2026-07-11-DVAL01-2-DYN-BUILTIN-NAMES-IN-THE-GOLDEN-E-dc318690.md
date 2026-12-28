## 0.34.0 - 2026-07-11 (DVAL01-2: dyn_* builtin names in the golden extern block)

DVAL01-2: the `dynval_runtime_golden.rs` `extern` block and `src/lib.rs`
references to the tagged-value builtin names move `lispy_*` -> `dyn_*`, tracking
the IIR name rename. The C runtime symbols (`__dyn_*`) were already renamed in
DVAL01-1a; this aligns the Rust-side names. Pure rename.

