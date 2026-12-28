## UNRELEASED - 2026-12-28 - sim/llvm calls a full heap, and only that, unmodelled (no-gc)

- LANG110 SM30: `sim/llvm` ending in `Limit(Heap)` is `unmodelled` (`no-gc`)
  in `op_conformance` (it panicked) and in `nib_conformance` (it was a reason
  with a line number), unless the oracle also ends at a heap limit. The rule is
  `tests/common/sm30.rs`.
- Every other limit, any other memory ending included (a global, a frame, an
  `alloca`), is a `crash` (LANG110 section 7.2): `op_conformance` fails on it and
  `nib_conformance` records `Crash(<limit>)`, never `no-gc`.
- The real LLVM columns also require an x86_64 host, not only a `clang` that
  names the pinned triple; other hosts print the `not-run` line.
