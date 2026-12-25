## [0.38.0] — 2026-07-12 (LANG-FULL E6d-3b: nil `const 0 : ref<…>` → `ref.null`)

The `const` lowering's nil special-case previously required an **empty** source
operand (`const : ref<LispyPair>` → `ref.null`). But `make_nil` and the E6d-3a
`list` desugar emit nil as `const 0 : ref<LispyPair>` — **with** an `Int(0)`
sentinel source — which fell through to `i32.const 0`. So nil became an `i32(0)`,
and `is_null` (`ref.is_null`) never recognised it: `null?` on the empty list, and
any cons-walk (`length`, …) that must stop at the terminator, failed — the walk
ran past the end into `struct.get` on an `i32` (trap: "expected a struct
reference, got I32(0)"). Fix: a `ref<…>`-typed const is nil when its source is
empty **or** `Int(0)`, so both forms emit `ref.null`. This aligns WASM with the
CLR backend, which already lowers `const 0 : ref<…>` to `ldnull`. (Car/cdr on a
list never dereference the nil tail, so E6d-1/E6d-3a were unaffected and stay
green.)

