## [0.25.0] — 2026-06-28 (AL8-trig — `f64_sin/cos/ln/exp` via `java.lang.Math`)

Extended the `f64_sqrt` arm to cover all five f64 ops: `f64_sqrt` → `Math.sqrt`,
`f64_sin` → `Math.sin`, `f64_cos` → `Math.cos`, `f64_ln` → `Math.log` (natural log),
`f64_exp` → `Math.exp`.  All emit `dload r; invokestatic java/lang/Math.<method>:(D)D;
dstore rd`.  HotSpot intrinsifies all five; no JNI overhead.

