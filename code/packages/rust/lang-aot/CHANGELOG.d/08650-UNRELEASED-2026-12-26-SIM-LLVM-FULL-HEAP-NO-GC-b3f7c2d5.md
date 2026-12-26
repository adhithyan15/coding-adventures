## UNRELEASED - 2026-12-26 - sim/llvm calls a full heap unmodelled (no-gc)

- LANG110 SM30: `sim/llvm` ending in `Limit(Memory)` is `unmodelled` (`no-gc`)
  in `op_conformance` (it panicked) and in `nib_conformance` (it was a reason
  with a line number), unless the oracle also ends at a heap limit. The rule is
  `tests/common/sm30.rs`.
- The real LLVM columns also require an x86_64 host, not only a `clang` that
  names the pinned triple; other hosts print the `not-run` line.
