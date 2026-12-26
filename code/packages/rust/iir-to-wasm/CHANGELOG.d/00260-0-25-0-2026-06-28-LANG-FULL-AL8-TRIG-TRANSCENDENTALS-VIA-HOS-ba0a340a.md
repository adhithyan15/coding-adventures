## [0.25.0] — 2026-06-28 (LANG-FULL AL8-trig — transcendentals via host imports)

WASM has no built-in sin/cos/log/exp opcodes; the four ops are resolved via
host-imported functions `env.__sin`, `env.__cos`, `env.__ln`, `env.__exp`
(each `f64 → f64`).  `collect_module_features` detects usage; Step 3 assigns
import indices; Step 4 injects `FuncType` + `Import` entries; `emit_instr` emits
`local.get arg; call <import_idx>; local.set dest`.  The test host (`PrintHost`
in `lang_matrix.rs`) resolves these to Rust's `f64::sin/cos/ln/exp`.

