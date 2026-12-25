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
