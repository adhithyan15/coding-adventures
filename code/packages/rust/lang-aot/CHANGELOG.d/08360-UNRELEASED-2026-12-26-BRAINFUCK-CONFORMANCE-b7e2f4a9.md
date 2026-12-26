## Unreleased — Brainfuck conformance harness (BF08, #23329)

### Added

- `tests/brainfuck_conformance.rs`: 52 corpus cases (46 run on the VM, JIT,
  Wasm, JVM, CLR, BEAM, LLVM and native engines; 6 front-end refusals).
  stdout bytes, exit status and trap kind are compared exactly.
- `tests/brainfuck_conformance/ledger.json`: today's result per cell, with the
  issue behind every divergence. It must equal a fresh run, so a regression and
  an unrecorded fix both fail. A JIT cell whose `main` was interpreted is
  `interpreted-fallback`, never a pass. The check fails while the ledger holds
  an `unfiled-divergence` cell.
- Negative controls: a reference interpreter with one injected fault (wrong
  wrap, no bounds trap, extra newline, UTF-8-decoded input) must turn cells red.
- `BRAINFUCK_CONFORMANCE_REQUIRE_TOOLS` names the engines that may not skip.

No engine changes. The ledger records open divergences (#22950, #22958, #22978,
#22995, #23055, #23323, #23326, #21505); it does not fix them.
