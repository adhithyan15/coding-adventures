# SQL CSV Source Conformance Corpus (`sql-csv-source-v1`)

Language-neutral conformance corpus for the pure `CsvTableReader`-injected
`sql-csv-source` adapter, compatible with `sql-execution-engine` and RFC 4180
`csv-parser` implementations across language lanes.

## Scope & Guarantees

1. **Pure Injected Table Boundary**: Storage and filesystem I/O are owned by the
   application boundary through `CsvTableReader`. This corpus models tables as
   in-memory `tableName -> csvText` maps.
2. **RFC 4180 Header Semantics**: Header extraction parses the first CSV record
   with a full RFC 4180 state machine (handling quoted headers containing commas,
   embedded newlines, `\r\n`, and `""` escaped quotes). Empty/whitespace-only
   column names and duplicate column names are rejected with `invalidHeader`.
   Unclosed quotes in headers or bodies are rejected with `malformedCsv`.
3. **Ragged-Row Semantics**: Matching `dart/csv-parser`, `swift/csv-parser`, and
   `go/csv-parser`, short data rows pad missing trailing columns with `""`
   (coerced to `null` / SQL `NULL`), while over-wide data rows truncate fields
   beyond `header.length`.
4. **Deterministic Coercion**: `coerce(value)` applies strict canonical rules in
   priority order without host `parseInt`/`parseFloat` ambiguity:
   - `""` -> `null` (SQL `NULL`)
   - `"true"` -> `true`, `"false"` -> `false` (case-sensitive; no trimming)
   - `^-?(?:0|[1-9][0-9]*)$` within signed 64-bit integer range -> `int`
   - `^-?(?:0|[1-9][0-9]*)(?:\.[0-9]+(?:[eE][+-]?[0-9]+)?|[eE][+-]?[0-9]+)$`
     parsing to a finite IEEE 754 `double` -> `float`
   - Everything else -> original `string` unchanged.
5. **Snapshot Semantics**: Each `schema`/`scan` call reads directly from the
   injected reader and returns fresh copies, so reader updates between calls are
   immediately visible and caller mutations never corrupt subsequent reads.
6. **Zero Payload Reflection Errors**: Error kinds are closed tokens
   (`tableNotFound`, `invalidTableName`, `malformedCsv`, `invalidHeader`,
   `budgetExceeded`) and never reflect caller table names or CSV cell values.

## Files

- `schema.json` — JSON Schema describing `cases.json`.
- `cases.json` — 47 literal conformance vectors across `coerce`, `schema`,
  `scan`, `snapshot`, and `query` operations.
- `CHANGELOG.d/` — Sharded CI-S20 changelog entries.
