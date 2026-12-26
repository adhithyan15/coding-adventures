## Unreleased - the crate owns its `Number::toString` oracle (LANG83 PR7e)

### Changed

- `write_number_matches_the_pr6a_layout_byte_for_byte` (was
  `…_formatter_…`) compares the 1,200 values with a test-local
  `number_to_string_oracle` over `vm_core::float_format::shortest_digits`,
  because LANG83 PR7e removed vm-core's `format_f64` with the `write_f64_js`
  builtin. `the_oracle_matches_host_node` pins the oracle to strings host
  `node` printed. No code change: the compiler has emitted no `write_f64_js`
  since 0.7.0.
- The same test now runs the values in batches of 100 `console.log`s, and
  where a host `node` is on `PATH` it runs each batch with `node -e` and
  compares the bytes too (like python-iir-compiler's sweep does with
  `python3 -I`), so all 1,200 values are checked against a real engine.

