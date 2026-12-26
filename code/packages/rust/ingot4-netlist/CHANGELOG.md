# Changelog: `ingot4-netlist`

## 0.2.1

- **Security fix (#23056).** `acc_cy_module`, `alu_module`, `decode_module`, `jcn_taken_module` and `pc_module` now go
  through `NetlistBuilder::define_once`.  A module already under a name they use is reused only if
  it is the circuit they would have built; before, any body under that name was silently
  instantiated, and now it is `BuildError::ModuleExists`.  Netlists of genuine builds are unchanged.
- **Behaviour change (#23056).**  `define_once` now charges the work of checking a reuse, so very
  many repeats of these helpers end in `BuildError::TooMuchReuseWork` (about 1 200 rounds of all
  four at the default limits) instead of running unbounded.  The idempotence test now checks 500
  rounds add nothing, and that a 100 000-round loop is refused.
- Tests only: the refusal loop in `hostile_resource` checks the name each helper returns, and is
  bounded by its count of requests instead of a 120-second wall clock.

## Unreleased

### Changed

- **Dropped the `nib-compiler` dev-dependency.**  `nib-compiler` lowers through
  the Route-A `compiler-ir` pipeline that LANG106 freezes, and the freeze gate
  (`code/scripts/compiler_ir_freeze.py`, landed in #21104 just after 0.2.0)
  counts dev-dependencies, so this crate was a new Route-A dependent and failed
  the gate on main.  The one test that needed it,
  `the_nib_sources_compile_to_the_committed_images`, moved to
  `nib-compiler/tests/ingot4_golden.rs` unchanged in substance: every golden
  `Gn.nib` still compiles to the image in its `Gn.expect.json`.  This crate now
  only reads the committed bytes; every other test is untouched.

## 0.2.0 (2026-12-08)

The top level (issue #20797, PF-046d; spec PF46d).

### Security review (before first push)

- **MEDIUM fixed: `top()` panicked on a builder that failed part-way.**  It
  checked the builder once, then sliced `cur` and `rom_data` by nibble
  offsets; a failed builder hands back empty buses, so calling `top` twice,
  declaring `clk`/`rst`/`rom_data`/`test` first, or a tight resource limit
  panicked (`range end index 4 out of range`).  It now stops as soon as the
  builder has failed, and `finish()` reports the sticky error.  New test
  `hostile_top::a_builder_that_fails_part_way_through_top_reports_an_error_not_a_panic`
  (failed on the old code) also sweeps 64 storage budgets below the need.
- **LOW fixed: `TopCpu::new` trusted the `rom_addr` width.**  A crafted
  70-bit port overflowed a shift in `state()`; a 20-bit one was silently
  truncated into the `u16` PC.  New `TopError::BadWidth` for anything outside
  `1..=MAX_PC_WIDTH`.
- **LOW fixed: the HALTED freeze test drove only NOPs.**  It clocked a
  one-byte ROM at PC 4, so the pins always read 0x00.  The byte is now
  placed at the frozen PC (while halted the phase stays 0, so the
  phase-1-only enables are covered by the gated `next_phase`).
- `Cargo.toml` version raised to 0.2.0 to match this entry; one test renamed
  to say what it checks (termination and invariants).
- Not changed: a two-byte instruction at 0xFF at W=8 shows as a false
  divergence in the test lock-step helper (it fails closed).

### Added

- `build_top(width)` (`src/top.rs`): the whole Ingot-4 CPU as an HNL netlist
  `ingot4_top_w{W}` for `W = 1..=16` (8 = Tiny Tapeout, 12 = architectural).
  The six blocks and `jcn_taken` are module instances; the top adds the fetch
  phase flop, an 8-bit instruction register, HALTED, the operand / jump-target
  / peek multiplexers and the `run = !HALTED` gating.  Ports: `clk`, `rst`,
  `rom_data[8]`, `test` in; `rom_addr[W]`, `dbg[4]`, `cy`, `halted`, `phase`
  out.  113 flops at W = 8 and 129 at W = 12 (PF46 section 5).
- `top(&mut NetlistBuilder, W)` (the inline form), `block_counts(W)` (per block,
  glue and total, flattened), `inst::*` instance names, `PROFILE_WIDTHS`.
- `TopCpu` (`src/topsim.rs`): a ROM-fed harness on `hardware-vm::hnl`.
  `clock`, `retire`, bounded `run`, `peek`, `reset`, `set_test`, and
  `state() -> CpuState` (PC, ACC, carry, R0..R15, stack slots and pointer,
  HALTED, phase, IR, read from the flops by name; a missing name is
  `TopError::MissingState`).  Never panics; every loop is bounded.
- `examples/top_counts.rs`: the README's count table.
- Tests: `tests/test_top.rs` (G1-G7, G5e, U1 against `intel4004-simulator` at
  every instruction boundary at both widths, 4-deep call wrap, hierarchical vs
  flat, HALTED freeze, reset, peek, JCN page, TEST pin, counts, error paths),
  `tests/hostile_top.rs` (hostile and seeded random ROMs), the lock-step
  harness `tests/common/lockstep.rs`.
- `code/specs/PF46d-ingot-4-top-level.md`: the top-level design (a new file;
  PF46 is untouched) with nine recorded decisions (D1-D9).
- `code/specs/data/ingot4/golden/`: byte-identical copy of the golden corpus
  from `claude/ingot-cpu-lockstep` (same paths, so the branches merge cleanly).

### Changed

- `hardware-vm` and `gate-netlist-format` are now normal dependencies (the
  harness is library code); `nib-compiler` is a dev-dependency (the test that
  the committed images equal what the compiler emits).
- `effect_certificate.json` re-emitted for the new sources.

### Results

- G1-G7, G5e, U1: no divergence from `intel4004-simulator` at any instruction
  boundary, W = 8 and W = 12.
- Cells / flops (flattened): W = 8: 803 / 113; W = 12: 867 / 129 (of which 58 /
  66 `BUF` glue cells).

## 0.1.0 (2026-12-07)

Initial release (issue #21019; epic #20816, PF46 section 10.2).

### Changed (adapted to the final `hnl-builder` API)

- Merged `claude/ingot-hnl-builder`.  The crate's sources needed no change:
  nothing here names `HARD_MAX_PINS`, `BuildError::TooManyPins` or builds a
  `Limits` literal without `..Limits::DEFAULT`, and no `match` on
  `BuildError` exists in the crate.  The per-block cell counts are unchanged
  (ALU 109, acc+cy 10, regfile 340, PC 4W-1, stack 3W+2 flops, decoder 78,
  `jcn_taken` 5); `effect_certificate.json` still verifies.
- `hostile_resource::hostile_hierarchy_amplification_is_counted_not_expanded`
  asserted that exactly `Limits::DEFAULT.max_cells / 109` (917) ALU instances
  fit.  Under the builder's new accounting an instance costs 1 plus the cells
  of its module (110), and two byte ledgers exist; the binding one is
  `max_flat_bytes` (120 MiB at the final defaults; the per-ALU price moved
  with each round of the builder's cost model, from about 138 KB and 751
  ALUs at 100 MiB), which stops the next ALU with
  `BuildError::TooManyFlatBytes`.  The test derives N at run time from
  `NetlistBuilder::usage().flat_bytes` on an oracle builder with the limit
  lifted to `HARD_MAX_FLAT_BYTES`, asserts the cell and storage ledgers have
  room at N, that N ALUs build and N + 1 is refused with the typed error.

### Security review (before first push)

Passed with LOW/INFO findings; the cheap ones are fixed:

- `test_integration::lockstep` compared `oracle.pc & mask` at W=8, which
  would have hidden an oracle PC past the netlist's 8 bits.  It now fails
  if the oracle's PC is outside the mask and compares unmasked.
- The `jcn_taken` oracle sample covers every accumulator value (was 0, 1,
  8, 15).
- Stale "100 MiB / 751 ALUs" figures and the `SeqIn::sparse` probability
  (`2^-(sparse + 1)`, not `2^-sparse`) corrected.
- Not changed: the ALU boundary test shows N instances are accepted at
  instance time, not that `finish()` succeeds (it re-prices and may refuse,
  failing closed); module forms trust an existing module of the same name
  (only the caller's own builder can define one).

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
