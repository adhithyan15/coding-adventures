## 0.13.0 — 2026-06-27 — BA7 historical real formatting

BA7 real `PRINT` now implements the historical formatter tail instead of the
three-fractional-digit foothold:

- Real output rounds half-up to six significant digits and trims trailing
  fractional zeroes (`1.234567` => `1.23457`, `.250000` => `.25`).
- Magnitudes outside the fixed-decimal window use signed, at-least-two-digit
  `E` notation (`123456789` => `1.23457E+08`, `0.0001234567` =>
  `1.23457E-04`).
- The formatter is split into small synthetic helpers for zero padding,
  rounded fixed-decimal output, and exponent notation so direct native AArch64
  stays under its frame-size limit.
- Verified by frontend unit tests, a native `lang-aot --lang basic` smoke, and
  the all-backend `lang_matrix` BA7-2b cell on native / LLVM / WASM / JVM / CLR
  / VM / JIT.

