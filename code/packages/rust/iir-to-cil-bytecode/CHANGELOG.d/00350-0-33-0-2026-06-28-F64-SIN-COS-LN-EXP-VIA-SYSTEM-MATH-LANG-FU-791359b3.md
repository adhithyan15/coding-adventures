## [0.33.0] — 2026-06-28 — `f64_sin/cos/ln/exp` via `System.Math` (LANG-FULL AL8-trig)

Extended the `f64_sqrt` arm to cover all five f64 ops: `f64_sqrt` → `Sqrt`,
`f64_sin` → `Sin`, `f64_cos` → `Cos`, `f64_ln` → `Log` (natural log),
`f64_exp` → `Exp`.  All emit:
`load_var src; call float64 [System.Runtime]System.Math::<Method>(float64); store_var dest`.

