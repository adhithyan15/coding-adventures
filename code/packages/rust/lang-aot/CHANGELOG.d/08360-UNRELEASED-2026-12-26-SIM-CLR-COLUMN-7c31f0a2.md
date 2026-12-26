## Unreleased - 2026-12-26 - `sim/clr`: the shipping IL runs without .NET (#23608)

### Added

- `op_conformance` gains a `sim/clr` column: the text of
  `compile_iir_to_cil_text` is loaded, verified and interpreted by
  `clr-il-machine`. Every case the CLR declares it lowers must pass, or be
  named in the exact `SIM_CLR_UNMODELLED` list (empty).
- `nib_conformance` checks that the same machine reaches the verdict the
  committed ledger records for real `dotnet` on every run row. It is a test,
  not yet a ledger column.
- `tests/clr_il_machine_differential.rs`: one `.il` program run on real
  `dotnet` and on the machine, compared byte for byte (skips without .NET).
