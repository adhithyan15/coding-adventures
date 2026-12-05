# Changelog

## [Unreleased]

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [0.1.0] — Unreleased

Initial implementation of the event-driven simulator. Combinational scope; covers the canonical 4-bit adder smoke test end-to-end.

### Added
- `HardwareVM`: top-level simulator that initializes from an HIR document, drives inputs via `set_input`, reads via `read`, supports `force`/`release`, and emits `Event(time, signal, new_value, old_value)` to subscribers.
- `evaluate(expr, lookup)`: HIR expression evaluator handling Lit, NetRef/PortRef/VarRef, Slice, Concat, Replication, UnaryOp, BinaryOp, Ternary. Bitwise + arithmetic + shift + comparison + logical ops all implemented.
- `referenced_signals(expr)`: dependency analysis for sensitivity inference on continuous assignments.
- Sensitivity tables: each ContAssign indexes by which signals it reads; updates propagate when those signals change.
- 4-bit adder runs end-to-end: 5+3 → sum=8 cout=0; 15+1 → sum=0 cout=1.

### Added (PF-046b)
- `HnlSimulator` (`hardware_vm/hnl.py`): executes flat HNL netlists with
  `DFF`/`DFF_R`/`DFF_S`/`DFF_RS` (rising-edge, async reset/set, sample-then-update),
  all built-in combinational cells, `CONST_*`; raises on combinational loops.
- New dependency on `coding-adventures-gate-netlist-format`.
- Acceptance tests: 4-bit counter (0..15 wrap, mid-count reset), JSON round-trip,
  shift-register race test.

### Out of scope (v0.2.0)
- Behavioral processes (always/initial/process).
- `wait`, `@`, `#delay`.
- 9-state StdLogic resolution.
- Clocked sequential simulation (no delta cycles past 0).
- Multi-driver tristate resolution.

### Quality
- 70% test-coverage gate.
- ruff clean.
