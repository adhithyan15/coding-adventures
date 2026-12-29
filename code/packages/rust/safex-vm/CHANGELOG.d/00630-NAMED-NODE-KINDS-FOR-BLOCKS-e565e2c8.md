# Named node kinds for blocks

- `NodeKind::Intersect(children)` and `NodeKind::Except { child, excluded }`
  replace the `NotInM1` variants of the same names, with `Ir::intersect` and
  `Ir::except`. They are refused exactly as before (`SFX-M1-001`).
- Breaking for anyone who matched on `NotInM1::{Intersect, Except}`, or matches
  `NodeKind` or builds `Limits` exhaustively.
- Having children, they are now held to the tree rules first: a shared or
  later child is `SFX-IR-001`.
- `Limits::max_determinization_states` (default 4,096), not read yet.
