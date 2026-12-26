# Changelog: `hnl-bricks-mem`

## 0.1.2

- **Security fix (#23056).** `read_reg_module`, `rom_image_module`, `register_module`, `regfile_module`, `up_counter_module` and
`stack_module` now go
  through `NetlistBuilder::define_once`.  A module already under a name they use is reused only if
  it is the circuit they would have built; before, any body under that name was silently
  instantiated, and now it is `BuildError::ModuleExists`.  Netlists of genuine builds are unchanged.

## Unreleased

- **New bricks (ING05 B2, #21578): `read-reg` and `rom-image`.** `read_reg*` is the register of a
  synchronous read (`clk rst en d -> q`). `rom_image*` builds a ROM from gates: the image is a
  parameter, the table a shared `MUX2` decision diagram (capped at 32,768 nodes), the module name
  carries 12 hex digits of the image digest, `read` is `async` or `sync1` (registered address).
  Every bad parameter is a typed error. New dependency: `coding_adventures_sha256`.
- **Fix: the release envelope no longer fails on a busy runner.**
  `tests/hostile_release.rs` asserted 2 s of wall clock per shape. It failed 6
  of 13 scheduled main runs (issue #22497) with the code unchanged, each time
  while `hnl-aig`'s 1.6 GB ceiling test was building in the same shard; a
  different shape failed each time. Locally, under 12 busy loops on 4 cores,
  the old test failed with `wires_250k: 12.089s exceeds 2s`. The test now
  asserts work as counts, per shape, next to the unchanged memory bound:
  - `hnl-builder`'s flat-work and storage ledgers, read with `usage()` just
    before `finish()`, at the measured count plus 2%;
  - the allocation count and the bytes allocated, from a counting allocator
    in the example, at the measured count plus 10%. The margin is for the
    standard library on CI's newer stable.

  The measured counts are in a `BUDGETS` table in the test. Every listed
  shape must have a budget, and `every_shape_is_covered` checks that. The
  counts were identical in three runs of the suite, one of them under 12 busy
  loops, in which the same shapes passed at up to 20 s of wall clock. `secs=`
  is still printed, as information only.
- **The example prints the counts for every shape.**
  `examples/bricks_mem_worst_case.rs` now prints `work=`, `stored=` (until
  now printed for the `fill_*` shapes only), `allocs=` and `alloc_bytes=`. It
  also has a negative-control shape, `waste_regfile_built_twice`, which is
  not in `list` or `all`: it builds the `regfile_512x32` design twice, with
  the same ledgers and twice the allocations. The new test
  `wasted_work_is_caught_by_the_budget` checks that the budget catches it at
  2.00 times the allocations. The test also holds `wires_raised` and
  `cells_raised` to the budgets of `wires_250k` and `cells_100k`: the
  ledgers catch them at 1.50 times the storage and 1.37 times the flat work.
  A manual mutation of `hnl-builder`, not committed, copied the instance
  list every 4,096 cells; it failed `cells_100k` at 3.17 times its
  allocation budget.
- **Not counted:** a loop that slows down without allocating. The test's
  documentation says so, and the printed seconds are where such a slowdown
  would show. The library is unchanged. The counting allocator and the
  clock live in the example, and the library has no `unsafe` and no global
  state.

## 0.1.1

- **Fix: the release envelope test could run another crate's binary.**  The example
  `worst_case` is renamed `bricks_mem_worst_case`.  Every workspace package writes its
  examples into the one shared `<target>/release/examples/` directory, and three other
  crates (`gate-netlist-format`, `hnl-aig`, `hnl-flat`) also had an example called
  `worst_case`.  `tests/hostile_release.rs` runs the example by path, so on a CI shard
  that tested `hnl-aig` alongside this crate it ran `hnl-aig`'s binary.  That binary
  printed nothing for this crate's shape names, and three tests failed with
  "bad output".  The BUILD files, the README, the example's usage text (which still
  said `-p hnl-builder`) and the test are updated.  No library code changed.

## 0.1.0

Initial release: created by ING05 slice K2 (the crate split) by moving files out of
`hnl-builder`'s `datapath` module **whole, with no function edited**.  Only `use` paths changed
(`crate::builder::...` became `hnl_builder::...`).  Module names are pure functions of the
parameters and an HNLF identity is the SHA-256 of the flat file, so no netlist hash changed; the
Ingot-4 receipts, evidence and goldens are byte-identical.

- From `datapath/seq.rs`; depends on `hnl-bricks-comb`.
- Tests moved from `hnl-builder`: `test_seq`, `test_props`, `test_integration`, `hostile_arith`, `hostile_fuzz`,
  `hostile_release`, the examples `cell_counts` and `worst_case`, and the datapath-using tests split out of
  `hostile_input`, `hostile_resource` and `test_branches`.  New: `test_feedback` (the incrementer form of
  `hnl-builder`'s feedback test).
