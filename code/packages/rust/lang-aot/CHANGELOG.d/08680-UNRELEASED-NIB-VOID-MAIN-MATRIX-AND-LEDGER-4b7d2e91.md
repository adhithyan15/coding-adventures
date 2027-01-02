## Unreleased - 2027-01-01 (nib: void-`main` matrix rows and ledger, #21480)

- Two new `lang_matrix` rows, each on all eight backend columns: `fn main() { }`
  and `static s: u8 = 5; fn main() { }`, both `Expect::Exit(0)` per NIB00 N11
  (the oracle `nib-semantics` yields `u8` 0). Nib row/cell counts move 95/756
  to 97/772, and `LANG-VM-FEATURE-COVERAGE.md` records the two rows.
- Conformance ledger regenerated for the fix: the `llvm`/`jvm`/`native`
  `#21480` cells of the six void-`main` rows (`issue21480-main-void-empty`,
  `issue21480-main-void-static`, `spec-n11-results-01`,
  `spec-n11-results-04`, and `jvm`/`native` of the `audit-spec-ex4/ex5`
  VERBATIM rows) are now `pass`. The VERBATIM `llvm`/`wasm`/`clr` cells
  still fail on the dest-less void call (#21476, lane #24482), and the `jit`
  `interpreted` cells still carry #21482.
