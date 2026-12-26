## Unreleased - 2026-12-26 - `sim/clr`: the shipping IL runs without .NET (#23608)

### Added

- `op_conformance` gains a `sim/clr` column: the text of
  `compile_iir_to_cil_text` is loaded, verified and interpreted by
  `clr-il-machine`. Every case the CLR declares it lowers must pass, or be
  named in the exact `SIM_CLR_UNMODELLED` list (empty).
- `nib_conformance` checks that the same machine reaches the verdict class the
  committed ledger records for real `dotnet` on every run row. A load
  rejection, internal fault, limit or missing result never counts as
  agreement; the rows both refuse to load are listed in
  `SIM_CLR_LOAD_REJECTED`. It is a test, not yet a ledger column.
- `tests/clr_il_machine_differential.rs`: one `.il` program run on real
  `dotnet` and on the machine, compared byte for byte. Without .NET it reports
  `not-run (tool missing: X): <test>` on standard error.
