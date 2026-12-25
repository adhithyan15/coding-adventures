## Unreleased - hardening from the Warrant contract

### Fixed

- A cycle is reported as each node once, then the first again.
- `hasCycle` and the cycle search no longer recurse (CWE-674).
- Edge properties and labels no longer share a NUL-joined key (CWE-1289).
- `transitiveClosure` and `transitiveDependents` never include the start node.
- A `__proto__` property key is stored like any other (CWE-1321).
- `affectedNodes` is one search, and no queue uses `shift()` (CWE-407).
- `toDot`, `toMermaid` and `toAsciiTable` escape names and labels (CWE-74).
- `toMermaid` declares isolated nodes.
- `toAsciiTable` handles 200,000 nodes without `RangeError`.

### Changed

- **Output text:** DOT identifiers are quoted; Mermaid uses ids `n0`, `n1`, ...
  with the names as labels.
- `toDot` refuses attribute names outside a fixed list and an unknown
  `rankdir`; `toMermaid` refuses an unknown `direction`.
- Both refuse an `initial` that names no node, with a fixed message. `toDot`
  also refuses `initial` when a node is named `""`.
- DOT and the ASCII table show zero-width and bidirectional characters as
  `\uXXXX`.
- The ASCII table measures each name once and stops at the size limit.

### Added

- `toAsciiTable(graph, { maxOutputBytes })`, `InvalidOptionError`,
  `OutputLimitExceededError`, `AsciiTableOptions`.
