## Unreleased - 2026-12-26 (CLR: standard input and output are bytes, #23323)

* New `tests/clr_raw_stdio.rs`: on real CoreCLR, all 256 byte values through a
  Brainfuck echo and through `input_more` / `input_str`, and integer output
  under a Swedish locale, each compared byte for byte with the VM.
