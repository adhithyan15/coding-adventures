# Changelog

## Unreleased

### Added

- Add a register-only RV32I topology test that compares four-stage and five-stage Core retirement timing and full architectural state with the sequential simulator.

- Test-only integration evidence that the shared D05
  `addi`/`sw`/`lw`/`beq`/exact-ECALL fixture runs on the reusable five-stage
  Core with actual snapshots, forwarding, retirement PCs, registers, and RAM.
- Test-only real-Core evidence for opt-in precise invalid-load selection,
  older store preservation, younger register/store suppression, wrapped
  RV32 address checks, and comparison against the sequential valid prefix.
- Test-only real-Core evidence for opt-in precise word stores: adjacent
  same-address store/load forwarding, WB commit receipts, precise store faults,
  branch suppression, cache write observations, and sequential architectural
  comparisons.
- Opt-in fixed-latency D-MEM service for precise flat-RAM word loads/stores,
  with in-order holds, request/wait observations, overflow-safe checked steps,
  and fixture-backed timing plus architectural-state comparisons.

- Added the normative `Rv32ISimulator` machine boundary with exact 64 KiB
  state, five M-mode CSRs, checked origin-aware loading and restore/direct
  access, typed fail-closed faults, complete transition traces, atomic steps,
  and transactional bounded runs while preserving every legacy consumer API.
- Added seven lifecycle/fault suites and a reproducible 256-case Python
  full-state differential corpus spanning every RV32I/CSR/MRET decode family.
- Corrected the checked boundary to reject malformed funct fields, selected
  RV32M encodings, non-ECALL privileged words, and unsupported CSRs instead of
  silently advancing them as unknown operations.
- Formatted the existing Rust package and established 91.46% line coverage
  (1,125/1,230) with strict Rustfmt, Clippy, and rustdoc checks green.
- Kept ECALL halt-token classification warning-free under the current stable
  Clippy without changing trap behavior.
- Added the standard RV32M `mul`, `mulhu`, `div`, `divu`, `rem`, and `remu`
  instructions to both simulator execution paths and the test encoder,
  including RISC-V-defined division-by-zero and signed-overflow results.
- Added bounded `run_loaded_with_limit` execution with an observable
  `ExecutionResult`, allowing compiler backends to distinguish a halted guest
  from one that exhausted its instruction budget.
- Rust 1.100 clippy (`-D warnings`) drift in `tests/python_differential.rs`: `needless_range_loop`: seed x1..x31 with `iter_mut().enumerate().skip(1)`; behaviour unchanged.

## [0.1.0] - 2026-03-19

### Added
- Full RV32I base integer instruction set (37 instructions)
- M-mode privileged extensions (csrrw, csrrs, csrrc, mret, ecall trap handling)
- CSR registers: mstatus, mtvec, mepc, mcause, mscratch
- Modular architecture: opcodes, decode, execute, csr, encoding, simulator
- 63+ tests covering all instructions
