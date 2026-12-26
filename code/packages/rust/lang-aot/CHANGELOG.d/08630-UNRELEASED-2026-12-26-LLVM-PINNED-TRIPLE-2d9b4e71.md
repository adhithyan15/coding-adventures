## UNRELEASED - 2026-12-26 - LLVM columns compile the pinned triple

- LANG110 SM03a: `op_conformance`, `conformance` and `nib_conformance` give
  `clang` the text for `x86_64-unknown-linux-gnu`, never the host's triple.
  `clang` runs where `clang -dumpmachine` matches it apart from the vendor;
  elsewhere the column prints a `not-run` line. macOS and Windows hosts
  therefore no longer run the real LLVM column in these three harnesses.
- `tests/common/sm03a.rs` holds the triple rule and `report_not_run`.
