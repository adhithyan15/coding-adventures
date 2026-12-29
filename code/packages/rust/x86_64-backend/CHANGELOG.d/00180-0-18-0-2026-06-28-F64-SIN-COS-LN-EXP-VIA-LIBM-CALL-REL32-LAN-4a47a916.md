## 0.18.0 — 2026-06-28 — `f64_sin/cos/ln/exp` via libm `call rel32` (LANG-FULL AL8-trig)

Transcendentals call libm via `call_rel32` with `PltRel32` external relocs:
`movsd xmm0,[src]; call sin/cos/log/exp; movsd [dest],xmm0`.
Both System V AMD64 and MS x64 pass/return the first f64 in xmm0.
Mapping: `f64_ln` → `call log` (libm natural log is `log`, not `ln`).
libm is pre-linked on Linux (`-lm`) and macOS (`-lSystem`).

