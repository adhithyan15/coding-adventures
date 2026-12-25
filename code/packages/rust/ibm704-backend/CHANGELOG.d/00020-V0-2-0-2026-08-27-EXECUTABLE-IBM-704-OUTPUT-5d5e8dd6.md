## v0.2.0 — 2026-08-27 — executable IBM 704 output

* Emits canonical big-endian IBM 704 transport.
* Places constants in an addressable literal pool instead of treating CLA's
  address field as an immediate.
* Rejects instruction plus literal output beyond the 32K-word address space.
* Bounds caller-controlled CIR before allocation and supports absolute
  per-function relocation for safe multi-function module emission.
* Canonical `42` is now `CLA 2; HTR 0; +42` (15 bytes).

