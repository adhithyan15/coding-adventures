### Changed: the `datapath` module moved out (ING05 slice K2)

`hnl_builder::datapath` is deleted; this crate keeps only `NetlistBuilder` and the core builder API.  The
files moved whole, with no edit to any function body (only `use` paths changed), so every module name and
every netlist hash is unchanged.  There is no shim and no re-export: the old path simply stopped existing.

- `datapath/arith.rs`, `datapath/select.rs`, `clog2`, `MAX_DECODER_BITS` and `MAX_PORTS` (from
  `datapath/mod.rs`) are now the crate `hnl-bricks-comb`.
- `datapath/seq.rs` (registers, register files, up-counters, stacks) is now the crate `hnl-bricks-mem`,
  which depends on `hnl-bricks-comb`.
- Tests that exercise those blocks moved with them: `test_arith`, `test_select` to `hnl-bricks-comb`;
  `test_seq`, `test_props`, `test_integration`, `hostile_arith`, `hostile_fuzz`, `hostile_release` and the
  `cell_counts` and `worst_case` examples to `hnl-bricks-mem`.  The datapath-using tests inside
  `hostile_input`, `hostile_resource` and `test_branches` were split out into files of the same name in
  `hnl-bricks-mem/tests`; the builder-only tests stay here.
- `test_builder::feedback_via_preallocated_q` now writes its incrementer out of XOR and AND gates (this crate
  cannot depend on the brick crates); the original form is `hnl-bricks-mem/tests/test_feedback.rs`.
- New `tests/test_core_workloads.rs` restores builder-level coverage with workloads written from plain gates
  (4096-bit ripple and 4095-deep mux chain built iteratively, cell and net budget exhaustion, module reuse,
  hierarchical vs flattened vs JSON round trip simulating identically).
- The crate description and the README no longer list the datapath blocks.

## 0.1.0 (2026-12-07)

Initial release (issues #21018, #20798; epic #20816).

