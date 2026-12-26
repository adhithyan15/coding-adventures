## 0.1.0: the semantic tree (UI96 brick 6)

- `Node`, `Name` (never empty; `authored_name!` checks at compile time), the closed
  `Role` and `ActionKind` sets, risk classes (undeclared is irreversible), text
  provenance, the sticky `sensitive` flag and `NodeId`s tagged with their tree
  and generation.
- `SemanticTree` with `Limits`, iterative walks and unchanged-on-refusal edits.
- `AgentNode`, the filtered view: authored text only by default; a sensitive
  value is absent.
- The kernel roster starts with `HostButton` and its semantics table.
- Containers and decorative images are a `Structure` with no action, value or
  secret.
- Names refuse bidirectional controls and noncharacters; combining-only and
  private-use names count as invisible.
- Sensitive values have their own cap, stay out of the shared text budget, and
  hide the states that follow from them.
- Developer strings and numbers come only from literals, through macros.
- `replace` keeps an element's relations; `rename` moves references with it.
