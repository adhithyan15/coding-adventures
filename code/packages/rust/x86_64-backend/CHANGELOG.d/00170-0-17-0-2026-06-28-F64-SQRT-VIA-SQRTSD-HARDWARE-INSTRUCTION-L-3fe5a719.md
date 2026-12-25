## 0.17.0 — 2026-06-28 — `f64_sqrt` via `SQRTSD` hardware instruction (LANG-FULL AL8-sqrt)

The x86_64 backend now lowers `f64_sqrt dest <- src` to:
`movsd xmm0,[src]; sqrtsd xmm0,xmm0; movsd [dest],xmm0` — one SSE2 hardware
instruction, no libm call.  Uses the new `x86_64-encoder v0.6.0` `sqrtsd` method.

