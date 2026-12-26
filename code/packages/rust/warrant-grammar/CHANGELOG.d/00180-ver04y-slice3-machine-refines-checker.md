# Check `machine` and `refines` (VER04y slice 3)

Version 0.9.0. The checker now accepts and checks the `machine` and `refines` declarations of
`profile machine` (VER04y 13, row 3; GitHub issue #21618). It reads types and syntax only; it
evaluates no model body (the evaluator still fails closed on a machine document, which is
slice 4).

- **Flat-able types (3.2, `W0817`).** A machine state, input and output must be FT: `Bool`,
  `Bits<N>`, a record of 1..32 FT fields, or a tuple of 2..8 FT components, nested at most 4
  deep, with every leaf path at most 256 bytes and the adapter identifier `f<i>_<path>` at most
  256 bytes. Sizes are memoised per named record, so a shared DAG costs linear work and an
  oversize type stops early.
- **`set` (3.5).** `set(aggregate, field-or-index, value)` is a hardware builtin: `W0810` when
  used as a name in a hardware or machine document, `W0301` when mistyped. It is checked, not
  yet evaluated.
- **`machine` rows (4.3, `W0815`)** and **`refines` rows (5.4, `W0816`)**: duplicates, missing
  rows, wrong model kinds and signatures, step range, `ext`/`done`/`obs` indices, and `control`
  paths. Unknown names are `W0202`.
- **`abs` (5.3).** Evaluated abstractly as wiring only: parameter, `.field`/`.INT`,
  `extract`, `concat`, `bit`, record and tuple construction, grouping. Any other form is
  `W0816`. Coverage and completeness: no implementation bit feeds two specification bits, and
  every implementation leaf is wholly read or named in `control`, never both.
- **API.** `CheckedWarrantModule` gains `machines` and `refinements`; new `CheckedMachine`,
  `CheckedRefines`, `FlatLeaf`, `MachineLimits` (state bits 256/1024, io bits 64/128, steps
  4/8: default/ceiling; zero or above the ceiling is `W0602`),
  `check_hardware_with_machine_limits`, `Checker::with_machine_limits`, and
  `DiagnosticCode::W0817`. 64 machines and 256 claims per document (`W0602`).
- **Tests.** `tests/machine_checker.rs` (26 tests): a 206-case corpus in
  `code/specs/fixtures/warrant-profile-machine-check-v1/`, each limit at and one past its
  value, hostile inputs (a 32^4 type DAG, record chains, abs cycles, a 300-deep `abs`), and a
  test that a model body which would run for minutes is never evaluated. `BUILD` and
  `BUILD_windows` also run it in release.
- `set` is now a reserved name in the parser's hardware reservation (`W0810`).

Divergences from VER04y, for the spec owner: 4.3 says `W0203` for an unknown name where this
codebase's `W0203` means cycle, so unknown names are `W0202`; 5.4 "not a machine" is `W0202` for
an unknown name and `W0816` for a name of another kind; the 5.4 `steps` ceiling is taken from
`MachineLimits` (default 4); the 14 case "a spec bit with no source" cannot be reached with
wiring-only forms (literals are refused first) and is defended in code without a test. Limits
`max_input_bits`, free bits per obligation, `W0812`/`W0813` and `W0818`-`W0821` belong to later
slices.
