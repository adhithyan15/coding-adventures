## 0.1.0

- Initial Dart lane of `sql-csv-source` (`coding_adventures_sql_csv_source`):
  pure `CsvTableReader`-injected `DataSource` adapter backed by
  `coding_adventures_csv_parser` and implementing
  `coding_adventures_sql_execution_engine`'s `DataSource` interface.
- Added RFC 4180 first-record state-machine header extraction (supporting quoted
  headers with embedded commas, newlines, `\r\n`, and `""` escapes), empty and
  duplicate header rejection, ragged-row short-pad-null and over-wide-truncate
  passthrough, deterministic `coerceCsvValue` matching `sql-csv-source-v1`,
  `MapCsvTableReader`, and `CallbackCsvTableReader`.
- Standing Rule #20 compliance: centralized `constants.dart` and
  `messages.dart`, closed `sealed class SqlCsvSourceException implements
  SqlExecutionException, Exception`, zero caller payload reflection, UTF-16
  scalar validation, and incremental UTF-8 byte/column/row/cell budgets.
- Verified against all 47 `sql-csv-source-v1` conformance vectors, 5-Class
  Security Showcase, 200-case PRNG property tests, and 10,000-iteration fuzz
  loop.
