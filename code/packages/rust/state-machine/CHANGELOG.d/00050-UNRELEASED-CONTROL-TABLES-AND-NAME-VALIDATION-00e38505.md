## Unreleased: control tables and name validation

### Added

- `table`: compiled `no_std` tables for `control/v1` machines, and their
  vector file.
- `analysis`: completeness checks, Mermaid and DOT diagrams.
- `names`: the one identifier grammar for names that become code.

### Security

- `analysis::check` reports `BadName` for machine, state and event names, not
  only guard and effect names (#22776).
- `vectors_json` and, for `control/v1`, `to_mermaid` panic on a name outside
  the grammar instead of writing it.

### Fixed

- Ambiguous rustdoc link to `minimize`.
- `analysis::check` groups rows by (state, event) once, refuses more than
  65,536 pairs (or too much matcher work) with `Finding::TooLarge`, and keeps at
  most 256 findings, then `Finding::Truncated`.
- `to_mermaid` and `diagram_block` panic on a state id, name or reference that
  is not a declared identifier, in every profile where it would be written.
- `check` reports a `control/v1` transition on an undeclared event.
