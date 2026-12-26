## Unreleased - 2026-12-26 (CLR: simulator line endings match CoreCLR, #23323)

* `tests/clr_raw_stdio.rs` reads the same CR/LF inputs with `input_str` on
  `clr-simulator` and on real `dotnet` and compares the lines.
