## `sim/beam`: emitted BEAM modules run with no Erlang (#23610)

- `op_conformance` has a `sim/beam` column: 109 cases pass on
  `beam-strict-machine` and 14 are listed as unmodelled.
- `nib_conformance` checks that the machine reaches the verdict class the
  ledger records for real `erl` (425 rows agree; the 5 rows `erl` refuses to
  load are listed).
- `beam_strict_machine_differential` compares the machine with real `erl`, and
  fails if `iir-to-beam` can emit something the machine does not know.
