# `coding_adventures_sql_csv_source`

Pure `CsvTableReader`-injected `DataSource` adapter connecting
`coding_adventures_csv_parser` to `coding_adventures_sql_execution_engine`.

## Features

- **Zero Host I/O (`capabilities: []`)**: CSV payloads arrive exclusively
  through the injected `CsvTableReader` (`MapCsvTableReader` for immutable
  in-memory snapshots, `CallbackCsvTableReader` for live/dynamic reads).
- **RFC 4180 Header Extraction**: Scans the first CSV record using a full
  RFC 4180 state machine, preserving exact order for quoted headers with
  embedded commas, newlines, `\r\n`, and `""` escaped quotes.
- **Deterministic Coercion (`coerceCsvValue`)**:
  - `""` -> `null` (SQL `NULL`)
  - `"true"` / `"false"` (case-sensitive) -> `bool`
  - Canonical signed 64-bit base-10 integer -> `int`
  - Canonical finite IEEE 754 float -> `double`
  - Everything else -> original `String`
- **Standing Rule #20 Diagnostics**: Closed
  `sealed class SqlCsvSourceException implements SqlExecutionException, Exception`
  with centralized `constants.dart` and `messages.dart` and zero reflection of
  caller table names or CSV cell contents.

## 5-Class Security Showcase

1. **Injection / Table-Name Validation**: Rejects empty, oversized
   (`> maxTableNameLength`), NUL-containing (`0x00`), and lone-surrogate table
   names before consulting the reader.
2. **Resource Exhaustion (CWE-400)**: Enforces incremental UTF-8 byte budget
   (`maxCsvBytes = 4 MiB`, no upfront `utf8.encode` allocation), column cap
   (`maxColumns = 1024`), row cap (`maxRows = 100000`), and cell length cap
   (`maxCellLength = 262144`).
3. **Malformed Encoding / State Corruption**: Validates UTF-16 scalar pairing,
   rejects unclosed quotes in headers or bodies as `malformedCsv`, and rejects
   empty/whitespace-only or duplicate headers as `invalidHeader`.
4. **Information Disclosure (Zero Payload Reflection)**: Every
   `SqlCsvSourceException` subclass emits static messages only (`cause == null`)
   and is rethrown directly by `SqlExecutionEngine.execute`.
5. **Cross-Call State Isolation**: `MapCsvTableReader` stores an unmodifiable
   defensive copy; `schema()` and `scan()` return fresh collections so caller
   mutations never taint future reads.
