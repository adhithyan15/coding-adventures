# Changelog

## Unreleased

### Added

- Initial slice of #20807: `gen` / `check` over the Ingot-4 golden corpus (G1-G7, G5e from
  PF46 section 10.3 plus the hand-assembled carry program U1) in
  `code/specs/data/ingot4/golden/`.
- `gen` compiles each input (`nib-compiler`, or `intel-4004-assembler` for `U1.asm`), runs both
  4004 oracles in lock step through `cpu-lockstep`, and writes `<name>.hex` and
  `<name>.expect.json`; `check` re-derives them, fails on any byte of drift and compares every
  final state with the PF46 table (owner decision: G5 takes the then arm, G6/G7 required).
- File access through an injected `Store` (`DirStore` with name grammar, `..` refusal, symlink
  refusal, 64 KiB read cap; `MemStore` for tests).
- A `catch_unwind` around `nib-compiler`, which panics on lexically invalid source.
