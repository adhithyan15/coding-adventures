## Unreleased - Capability taxonomy: device categories (#24092)

- **Breaking:** manifest loading now fails closed. An unknown pair, an
  unreadable entry, a non-array `capabilities` or a non-string legacy list item
  rejects the whole manifest instead of being accepted or skipped.
- Accept the seven device categories and enforce their target grammars and the
  `web-storage:` form; browser storage covers no file access.
- `CAPABILITY_TAXONOMY` and each of its rows are frozen.
- `CAPABILITY_RULES` and each of its rules are frozen.
