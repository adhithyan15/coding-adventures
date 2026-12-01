### Fixed

- `ir-to-intel-4004-compiler` (Rust): `ADD`/`ADD_IMM` now emit `CLC` so a stale carry no longer corrupts later additions (the same stale-carry bug fixed in the other lanes); `intel-4004-assembler` (Rust) gains the one-byte accumulator group so `CLC` assembles. The Rust lane does not yet lower `SUB`, comparisons, `AND`, `if` or `for`, so the other three codegen bugs cannot occur here.
