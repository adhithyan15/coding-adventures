# Changelog

## Unreleased

- Tests (#21520): `tests/n17_builtins.rs` runs `widen`, `digit` and `lo` on the 4004 simulator (every nibble and every bcd digit, expected values from the N17 definitions) and pins that `hi` is a clean refusal naming `nib-ir-compiler` and the missing shift.  The behaviour comes from `nib-ir-compiler`.

- Tests (#21520): `control_flow.rs` renames the locals `lo`/`hi` to `lb`/`ub`. NIB00 0.3.0 (N17) reserves `lo`, `hi`, `widen` and `digit` as conversion built-ins, so the type checker now refuses a local of that name (`nib.E12`); the properties pinned are unchanged.

- Tests (#21481): `while` and `*` are now refused by the type checker (`nib.E25-not-in-v1`) before the IR compiler, so `failclosed` and `control_flow` expect that id for them. The test that gave a `for` loop variable bounds (`lo..hi`) and assigned `hi` in the body used a program NIB00 N8 refuses (`nib.E18-for-bound-nonconst`); it now uses literal bounds, and `variable_for_bounds_are_refused` pins the refusal.

- Test programs that bound a comparison with `let r: u4 = x == y` now use
  `let r: bool` (NIB00 N5: a comparison is a `bool`; the type checker refuses
  the old form with `nib.E02-type-mismatch`).
- Added `tests/ingot4_golden.rs`: each Ingot-4 golden program
  (`code/specs/data/ingot4/golden/G1`-`G7`, `G5e`) compiles to the ROM image
  committed in its `expect.json`.  Moved here from `ingot4-netlist`, which
  dropped its dev-dependency on this crate so it is not a new dependent of the
  LANG106-frozen Route A.  The `"image"` field is read with a small scan (no
  new dependency on this frozen crate), with negative controls for the scan.

- Added `tests/control_flow.rs` (`&` and `if`/else over all 256 u4 pairs per operator, `for` including empty/reversed ranges, nested loops, early return, JCN page-range error) and AND_IMM mask tests; `tests/failclosed.rs` now covers the still-unimplemented constructs.

- Added `tests/expressions.rs`: comparisons over all 256 u4 pairs, `-`, chained `+`, nested parentheses and `2 +% 3 == 5`, compiled from Nib and run on the 4004 simulator.

- Added `tests/wrapping_add.rs`: Nib `+%` source compiled and run on the 4004 simulator (it did not compile at all before: `AND_IMM` was rejected).

- `compile_source` now returns an error for constructs `nib-ir-compiler` cannot compile (`if`, `for`, `&`, ...) instead of compiling a program with them silently removed; added `tests/failclosed.rs`.
- Added `tests/codegen_regressions.rs`: IR-to-simulator regression tests for the stale-carry fix. Nib source cannot yet exercise the other three codegen bugs in this lane (no `if`/`for`/`&`/`SUB` lowering), documented in the test module.

- Initial Rust port of the end-to-end Nib compiler.
