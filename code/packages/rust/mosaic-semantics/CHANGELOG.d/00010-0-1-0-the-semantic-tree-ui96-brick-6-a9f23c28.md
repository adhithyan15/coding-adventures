## 0.1.0: the semantic tree (UI96 brick 6)

- `Node`, `Name` (never empty; `authored_name!` checks at compile time), the closed
  `Role` and `ActionKind` sets, risk classes (undeclared is irreversible), text
  provenance, the sticky `sensitive` flag and generation-tagged `NodeId`s.
- `SemanticTree` with `Limits`, iterative walks and unchanged-on-refusal edits.
- `AgentNode`, the filtered view: authored text only by default; a sensitive
  value is absent.
- The kernel roster starts with `HostButton` and its semantics table.
