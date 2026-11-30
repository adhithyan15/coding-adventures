# coding_adventures_wasm_wast_parser

WebAssembly text format (WAT) and script (WAST) parser for Dart: source
text in, the shared `WasmModule` shape (or script directives) out.

- `tokenizer.dart`: bytes to tokens (atoms, strings with escapes, nested
  block comments).
- `sexpr.dart`: tokens to nested S-expressions, with annotation
  stripping and a nesting-depth guard.
- `numeric.dart`: WAT integer/float literals, including bit-exact hex
  floats and correctly-rounded decimal f32/f64 (differentially verified
  against Rust `str::parse`).
- `module.dart`: two-pass module builder — inline import/export
  desugaring, GC struct/array/`rec`/`sub` types, and a complete
  instruction encoder (folded and flat forms, SIMD/atomic/GC/`0xFC`
  families, structured control) emitting raw bytecode.
- `script.dart`: `.wast` directives (modules, registers, actions, every
  `assert_*` form), const values, NaN-class and per-lane expectations,
  `either`-folding, and module definition/instance.

Documented platform divergences from the reference: u64 limits above
`i64.max` saturate (no Dart `int` spelling); malformed short `(import)`
forms raise clean errors instead of panicking; a lone surrogate in the
source fails closed with `InvalidUtf8`.

## Testing

533 tests: 420 reference mirrors (tokenizer/sexpr/numeric/module/
script), oracle-verified float vectors, an exhaustive SIMD/atomic
encoding sweep, coverage-driven edge tests, property tests, and a
2000-iteration hostile-input fuzz campaign. Coverage gate: 95%+.
