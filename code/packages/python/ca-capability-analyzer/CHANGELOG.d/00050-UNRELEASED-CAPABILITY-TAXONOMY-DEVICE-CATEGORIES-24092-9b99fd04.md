## Unreleased - Capability taxonomy: device categories (#24092)

- **Breaking:** `normalize_capability` raises `ValueError` for anything outside
  the closed taxonomy instead of passing it through or returning `None`. Object
  aliases such as `process:exec`, `dynamic:eval` and `regex:re` are refused;
  the string forms are still accepted.
- Accept the seven device categories and enforce their target grammars and the
  `web-storage:` form; browser storage covers no file access.
- The legacy synonym tables are read-only mappings.
