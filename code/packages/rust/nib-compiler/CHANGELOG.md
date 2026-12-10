# Changelog

## Unreleased

- Added `tests/ingot4_golden_images.rs`: the Ingot-4 golden Nib programs (G1 to G7, G5e) compile to exactly the committed `code/specs/data/ingot4/golden/*.hex` images, read by a checksum-validating Intel HEX reader (with damaged-file tests).  Moved from `ingot4-netlist`, which no longer depends on this crate (LANG106 compiler-IR freeze).

- Added `tests/control_flow.rs` (`&` and `if`/else over all 256 u4 pairs per operator, `for` including empty/reversed ranges, nested loops, early return, JCN page-range error) and AND_IMM mask tests; `tests/failclosed.rs` now covers the still-unimplemented constructs.

- Added `tests/expressions.rs`: comparisons over all 256 u4 pairs, `-`, chained `+`, nested parentheses and `2 +% 3 == 5`, compiled from Nib and run on the 4004 simulator.

- Added `tests/wrapping_add.rs`: Nib `+%` source compiled and run on the 4004 simulator (it did not compile at all before: `AND_IMM` was rejected).

- `compile_source` now returns an error for constructs `nib-ir-compiler` cannot compile (`if`, `for`, `&`, ...) instead of compiling a program with them silently removed; added `tests/failclosed.rs`.
- Added `tests/codegen_regressions.rs`: IR-to-simulator regression tests for the stale-carry fix. Nib source cannot yet exercise the other three codegen bugs in this lane (no `if`/`for`/`&`/`SUB` lowering), documented in the test module.

- Initial Rust port of the end-to-end Nib compiler.
