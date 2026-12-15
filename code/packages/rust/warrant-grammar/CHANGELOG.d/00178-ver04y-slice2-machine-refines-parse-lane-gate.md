# Parse `profile machine`, `machine` and `refines`; extend the lane gate (VER04y slice 2)

Adds `Profile::Machine` (header `warrant NAME v1 profile machine`) and the two new
`Declaration` variants `Machine(MachineDecl)` and `Refines(RefinesDecl)`. The rows
are `MachineRow { kind: MachineRowKind, name }` and the ten-variant `RefinesRow`
(`Impl`, `Spec`, `Abs`, `Steps`, `Inv`, `Boundary`, `Control { paths: Vec<LeafPath> }`,
`Ext`/`Done`/`Obs { index, name }`). `machine` and `refines` are contextual words: the
shared `warrant.grammar` and `.tokens` and every v0 pin are untouched, and a model,
record or binding called `machine` in a pure, algorithm or hardware document still
means what it meant.

New diagnostics in the parser (`ParserErrorKind::MachineConstruct`, `MalformedMachine`,
`MalformedRefines`) and the checker (`DiagnosticCode::W0814`, `W0815`, `W0816`):

- **W0814**: `machine` or `refines` at declaration level in a document that is not
  `profile machine` (any other profile, and a v0 document); the two words used as a
  model, binding, constructor, record, type or row name inside `profile machine`.
- **W0815**: a `machine` block the grammar cannot read (not one of the six row words,
  no name, two names or two rows on one line, no colon, no rows).
- **W0816**: a `refines` block the grammar cannot read (not one of the ten row words,
  one row per line, `steps` not an integer literal, a malformed `ext`/`done`/`obs`
  index, an empty or malformed `control` path, and the reserved `impl netlist`).

Hostile-input bounds: 64 rows per machine, 256 per refines, 1,024 paths per `control`
row, 16 segments per path; budget errors (`Work`, `NodeBudget`, `RecursionDepth`) are
reported as themselves, never relabelled.

The lane gate is extended, not duplicated. `Profile::is_hardware_family()` is true for
`Hardware` and `Machine`; every place that read `profile == Hardware` reads it, so the
`_hardware` entries accept both **by reading `file.profile`** (no parameter added) and
every other entry refuses both with W0809. `LaneRefusal` gains a `profile` field and
its sentence names `machine` or `hardware`; `ParserError::refused_profile()`,
`CheckerErrorKind::UnsupportedLaneFor` and `CodegenErrorKind::UnsupportedLaneFor` carry
it. The hardware sentence and `CheckerErrorKind::UnsupportedLane` are unchanged.
`validate_realizations` refuses any offered `profile machine` module with W0809 (lane
`realizes-binding`), named or not, exactly as it does a hardware one (see 00179).

Slice 2 is the parser only. **`check_hardware` is fail closed for a document that holds
a `machine` or `refines`** (W0815 / W0816, "parsed but not yet checked, slice 3"), and
W0814 for a hand-built one in another profile. A `profile machine` document with no
machine checks as a hardware document does.

Tests: `tests/profile_machine.rs` (corpus runner and hostile inputs),
`tests/machine_lane_gate.rs`, and the 88 documents of
`code/specs/fixtures/warrant-profile-machine-v1/`.
