## 0.15.0 — 2026-06-28 — `f64_sqrt` via `FSQRT` hardware instruction (LANG-FULL AL8-sqrt)

The aarch64 backend now lowers `f64_sqrt dest <- src` to:
`ldr_d D0,[src]; fsqrt D0,D0; str_d D0,[dest]` — one hardware instruction,
no libm call.  Uses the new `aarch64-encoder v0.6.0` `fsqrt` method.

