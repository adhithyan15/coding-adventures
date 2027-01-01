# JSON Value & Serializer Conformance Corpus (`json-value-v1`)

Independent, language-neutral conformance vectors for D20 (`json-value` and
`json-serializer`) matching RFC 8259 and `code/specs/D20-json.md`.

## Files
- `schema.json`: JSON Schema describing `cases.json`.
- `cases.json`: 37 literal vectors covering parsing, numeric distinction
  (`int` vs `BigInt` vs `double`), string escaping and UTF-16 surrogate pairs,
  duplicate decoded object keys (last value wins in original slot), compact and
  pretty formatting (`indent_size`, `indent_char`, `sort_keys`,
  `trailing_newline`), and strict rejection cases (`outcome: "error"`).
- `CHANGELOG.d/`: sharded changelog (`CI-S20`).
