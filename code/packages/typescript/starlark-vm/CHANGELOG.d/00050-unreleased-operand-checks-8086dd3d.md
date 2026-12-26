## Unreleased: operand checks and linear search (CWE-1321, CWE-407)

### Security

- The operand of `LOAD_LOCAL` was used as a property name unchecked.
  `LOAD_LOCAL "__proto__"` reached the host's `Array.prototype`, which a
  program could then write to (CWE-1321). Every operand that selects a
  constant, name or local slot must now be a whole number in range, and a name
  must be a string; anything else is an `InvalidOperandError` (CWE-20). This
  covers `LOAD_CONST`, `STORE_NAME`, `LOAD_NAME`, `STORE_LOCAL`, `LOAD_LOCAL`,
  the closure opcodes, `LOAD_ATTR`, `LOAD_MODULE` and `IMPORT_FROM`.
- `in`, `find`, `count`, `split` and `replace` could take over a minute on two
  repetitive strings. They now search in linear time, in `src/search.ts`
  (CWE-407).
- `split()` with no separator silently dropped the last word of an over-long
  string that began with whitespace. It now raises.

### Changed

- Local slots stop at `MAX_LOCAL_SLOTS` (65,536).

### Added

- `tests/cwe-1321-407-operands-and-search.test.ts`.
