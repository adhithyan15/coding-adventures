# Changelog — hardware-vm

## [0.2.0] — 2026-12-07

### Changed

- Aligned with the tightened `gate-netlist-format` limits (`MAX_FLAT_CELLS`
  100k, `MAX_WIDTH` 4 096, `MAX_HIER_DEPTH` 64; owner decision: limits sized
  to about 10x need). The scale and recursion tests use the format's constants
  rather than hard-coded sizes. The async-chain helper uses one 1-bit net per
  link, because a single bus can no longer be wider than 4 096. Hierarchy
  tests now run on a 256 KiB stack, since the format's flatten is iterative.
  The measured worst case is 0.87 s and 270 MB at 100k cells, down from about
  8 s and 1.85 GiB at 1M.
- `Direction` is `Copy` in the format, so a redundant `.clone()` was removed.

### Added

- `hnl` module: cycle-accurate HNL simulator with flip-flops (#21017).
  `HnlSimulator` (one simulation) and `HnlSimulator64` (64 lanes) over a shared
  generic engine `HnlSimulatorG<L: Lane>`; `new`, `set_input`,
  `set_input_lanes`, `tick`, `read`, `read_lane(s)`, `cell_count`,
  `flop_count`; typed `HnlError`.
- Hierarchy is flattened with `Netlist::flatten()` and checked with `validate()`.
- Levelized combinational evaluation, two-phase flop update, async R/S.
- State access: `flop_names`, `state`, `load_state`, `load_state_named` (async R/S override loaded values).
- Depends on `gate-netlist-format`.
- 20 integration tests plus an ignored 1,000-cell x 10,000-cycle benchmark.

### Security and quality gates (#21017, ING00 section 9)

- **G-sec:** `#![forbid(unsafe_code)]`; `required_capabilities.json` (no
  capabilities); generated `src/capabilities.rs`; committed
  `effect_certificate.json`; capability analyzer lines (`--dir .`,
  `--check-module`, `--verify-cert`) in `BUILD` and `BUILD_windows`.
- **G2:** `tests/hostile_*.rs`, one group per applicable weakness class of
  registry v2 (CWE-20, 400/770/407, 674, 190/704, injection and encoding,
  362/367, memory safety), plus a seeded fuzz test with an independent
  reference model, a 64-lane-equals-64-scalar differential, and struct and JSON
  mutation (`HNL_FUZZ_ITERS` for long soaks).  1M-cell scale test (ignored in
  debug, run in release by `BUILD`).
- **G3:** `tests/test_integration.rs`: JSON -> `from_json` -> `validate` ->
  `HnlSimulator` on a hierarchical 4-bit counter, checked cycle by cycle against
  an integer model, scalar and 64-lane.
- **G1:** `src/hnl.rs` line coverage 98.12%, branch coverage 100.00% (LLVM
  instrumentation); commands, unreachable code and the weakness matrix are in
  the README.
- Unit tests for the private `levelize` and `sanitize`.
- README: Quality gates, Weakness matrix, loop and allocation audit, `OBSERVED:`
  list.

### Fixed

- **CWE-407:** the per-flop "is CLK a top-level input?" check scanned every
  signal for every flop (O(flops x signals)); it is now a precomputed
  input-bit table.  `load_state_named` was O(names x flops); it now uses a
  flop-name index built once.
- **CWE-400:** `settle` could spend `passes x cells` (quadratic) on a hostile
  asynchronous R/S chain.  A work budget, `MAX_SETTLE_WORK` (50M cell
  evaluations), now returns the new `HnlError::LimitExceeded`.
- **CWE-117/116:** `HnlError`'s `Display` put raw netlist and caller names into
  messages (`{name}`, instance names in `DerivedClock`/`Unsupported`/`Invalid`).
  Every message is now escaped (control and bidi characters as `\u{..}`) and
  capped at `MAX_ERROR_CHARS` (512).
- **CWE-704/190:** `Lane::lane(k)` for `u64` shifted by an unchecked `k`
  (panic in debug builds for `k >= 64`); lanes that do not exist now read 0.

### Changed

- New public items: `hnl::MAX_SETTLE_WORK`, `hnl::MAX_ERROR_CHARS`,
  `HnlError::LimitExceeded`.  `code/specs/hardware-vm.md` updated to match.
- `cargo fmt` applied to the crate (formatting-only changes in `eval.rs`,
  `tests/test_hardware_vm.rs`, `tests/test_hnl.rs`).

## [0.1.0] — 2026-06-13

### Added

- `HardwareVm::new(hir)` — constructs and bootstraps the simulator from an HIR document
- Sensitivity-map construction from `ContAssign` RHS expressions
- Cascade re-evaluation on input change (event-driven, stops at quiescence)
- `set_input` / `read` — drive inputs and read any signal
- `force` / `release` — debug override for any signal
- `subscribe` — register `Fn(&Event) + Send + 'static` value-change callbacks
- `stats()` — returns `RunResult` with event count, cont-assign run count, final time
- `eval` module: `evaluate()` (full expression evaluator) + `referenced_signals()`
- Supported operators: all arithmetic, bitwise, logical, comparison, reduction, shift, exponentiation
- 11 integration tests covering adder, AND gate, truth tables, force/release, subscribers, stats
- 1 doc-test in `lib.rs`
