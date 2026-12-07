# Changelog: `ingot4-netlist`

## 0.1.0 (2026-12-07)

Initial release (issue #21019; epic #20816, PF46 section 10.2).

### Added

- The six Ingot-4 blocks as netlist generators on `hnl-builder`, each as an
  inline function, a module definition and an instance helper:
  - `alu`: 4-bit ALU for all 12 datapath operations of the 21-opcode ISA
    (`HOLD`, `PASS_B`, `ADD`, `SUB`, `IAC`, `CMA`, `CLC`, `CMC`, `TCC`, `CLB`,
    `RAL`, `RAR`, `TCS`; op codes 13..=15 reserved = `HOLD`), op encoding
    documented as a truth table (`alu_op`).
  - `acc_cy`: accumulator + carry (5 reset flops with write enables).
  - `regfile`: 16 x 4 register file, one read port, two write ports (XCH and
    FIM pair writes), all 64 flops reset.
  - `pc`: program counter generic over `W` (`1..=16`), with `next = pc + en`
    (the JMS return address); `4W - 1` cells, no dead carry cell.
  - `return_stack` / `return_stack_n`: depth-3 (or `1..=16`) silently wrapping
    return stack generic over `W`.
  - `decode`: opcode byte + phase -> control lines for all 21 opcodes;
    everything else (and phase 1 of a one-byte opcode) decodes as NOP.
  - `jcn_taken`: the JCN condition test (helper beyond the six blocks).
- Error handling through the builder's sticky error; no panics; budgets
  reserved before emission; width policy `MAX_PC_WIDTH`, `MAX_STACK_DEPTH`.
- Checks against `intel4004-gatelevel` under `hardware_vm::hnl`: ALU exhaustive
  (8 192 vectors, 13 ops via the oracle CPU), decoder all 256 bytes x 2
  phases, accumulator/regfile/PC/stack 10 000 cycles x 64 lanes (PC and stack at
  W = 8 and 12, stack wrap with >= 4 nested calls).
- Sabotage controls: single-cell mutation sweeps over every cell of the ALU,
  decoder, PC and stack (survivors must be provably dead cells), plus named
  mutations (XOR->XNOR, AND->OR, dropped reset).
- G3 integration: a mini-core of all six blocks run in lock-step against
  `intel4004-simulator` on hand-assembled programs (LDM 5; XCH R2; LDM 7;
  ADD R2; nested calls; every opcode) and random programs, at W = 8 and 12.
- G-sec: `#![forbid(unsafe_code)]`, empty `required_capabilities.json`,
  generated `src/capabilities.rs`, committed `effect_certificate.json`, analyzer
  lines in BUILD/BUILD_windows, `hostile_*` tests (input, resource, fuzz;
  debug and release), `observed_*` tests, README weakness matrix.
- `examples/cell_counts.rs` regenerates the README cell and flop counts.

### Notes

- The kit's `stack` contains three dead cells (unused pointer carries); they
  are counted in `tests/observed.rs` and reported to the kit.
- Oracle disagreements (PF46 wins) are listed in the README and modelled in
  the tests.
