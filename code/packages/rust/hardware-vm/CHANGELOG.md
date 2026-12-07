# Changelog — hardware-vm

## [0.2.0] — 2026-12-07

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
