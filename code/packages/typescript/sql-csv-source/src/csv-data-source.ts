/**
 * csv-data-source.ts
 * ──────────────────
 * Thin adapter that implements the DataSource interface from
 * @coding-adventures/sql-execution-engine using CSV files from disk.
 *
 * Design
 * ------
 * The adapter is intentionally minimal. All the complexity of SQL evaluation
 * (filtering, joining, aggregation, ordering) lives in the execution engine.
 * This adapter's only jobs are:
 *
 *   1. Ask the injected CsvTableReader for the CSV text of a tableName
 *   2. Parse the CSV text into row objects via parseCSV from csv-parser
 *   3. Coerce each string value to its natural TypeScript/SQL type
 *   4. Report missing tables as TableNotFoundError
 *
 * Where the text comes from is not this package's business. A typical
 * application adapter maps `tableName` to `{dir}/{tableName}.csv`:
 *
 *   data/
 *     employees.csv
 *     departments.csv
 *
 * Query: "SELECT * FROM employees" → reader.readTable("employees")
 *
 * Type Coercion
 * -------------
 * CSV is untyped — every field is a string. The engine needs typed values
 * (null, boolean, number, string) to evaluate expressions like:
 *   WHERE salary > 80000   (number comparison)
 *   WHERE active = true    (boolean comparison)
 *   WHERE dept_id IS NULL  (null check)
 *
 * Coercion rules (applied in order):
 *
 *   | CSV string  | TypeScript value  |
 *   |-------------|-------------------|
 *   | ""          | null (SQL NULL)   |
 *   | "true"      | true              |
 *   | "false"     | false             |
 *   | "42"        | 42 (number)       |
 *   | "3.14"      | 3.14 (number)     |
 *   | "hello"     | "hello" (string)  |
 *
 * Column Ordering
 * ---------------
 * parseCSV returns Record<string, string> objects. In modern V8 (Node 16+),
 * string-keyed object properties do preserve insertion order when keys are
 * not array-like integers. However, to be explicit and safe, schema() reads
 * the first line of the file directly and splits on comma — this is a direct
 * read of the header row with zero ambiguity.
 *
 * File I/O
 * --------
 * This package performs no file I/O. Reading files is a host service, so the
 * consumer injects a narrow CsvTableReader and wires the real filesystem
 * adapter (node:fs, a virtual disk, an HTTP fetch ...) at the application
 * boundary. Tests pass an in-memory reader.
 */

import { parseCSV } from "@coding-adventures/csv-parser";
import type { DataSource } from "@coding-adventures/sql-execution-engine";
import {
  TableNotFoundError,
} from "@coding-adventures/sql-execution-engine";
import type { SqlValue, Row } from "@coding-adventures/sql-execution-engine";

/**
 * The one capability CsvDataSource needs: the CSV text of a table.
 *
 * Return `undefined` when the table does not exist. The reader owns the
 * mapping from table name to storage (for example `{dir}/{tableName}.csv`).
 */
export interface CsvTableReader {
  readTable(tableName: string): string | undefined;
}

/**
 * A DataSource backed by CSV text from an injected CsvTableReader.
 *
 * Each table the reader can serve is one queryable table.
 * Column names come from the CSV header row. Values are type-coerced
 * from strings to the most appropriate TypeScript/SQL type.
 *
 * @example
 *   const source = new CsvDataSource(reader); // reader wired at the app boundary
 *   const result = execute("SELECT * FROM employees WHERE active = true", source);
 *   result.rows.forEach(row => console.log(row));
 */
export class CsvDataSource implements DataSource {
  /**
   * @param reader - Supplies the CSV text for each table name.
   */
  constructor(private readonly reader: CsvTableReader) {}

  /**
   * Return column names for `tableName` in header order.
   *
   * Reads the first line of the CSV file and splits on comma.
   * This is fast (no full parse) and preserves the exact header order.
   *
   * @param tableName - Bare table name (e.g. `"employees"`).
   * @returns An array of column name strings.
   * @throws TableNotFoundError if the reader has no such table.
   */
  schema(tableName: string): string[] {
    const content = this.readFile(tableName);
    // Split on newline; take the first line (the header row).
    const firstLine = content.split("\n")[0]?.trim() ?? "";
    if (!firstLine) return [];
    // Split the header on commas → ordered column names.
    return firstLine.split(",").map((col) => col.trim());
  }

  /**
   * Return all data rows from `tableName` with type-coerced values.
   *
   * Uses `parseCSV` for full RFC 4180 support (quoted fields with
   * embedded commas, escaped double-quotes). Each string value is then
   * passed through `coerce()` to produce a `SqlValue`.
   *
   * @param tableName - Bare table name (e.g. `"employees"`).
   * @returns Array of row objects. Empty array if no data rows.
   * @throws TableNotFoundError if the reader has no such table.
   */
  scan(tableName: string): Row[] {
    const content = this.readFile(tableName);
    // parseCSV returns Record<string, string>[] — all values are strings.
    const strRows = parseCSV(content);
    // Coerce each string value to its natural SQL type.
    return strRows.map((row) =>
      Object.fromEntries(
        Object.entries(row).map(([k, v]) => [k, coerce(v)])
      )
    );
  }

  /**
   * Read the CSV file for `tableName`.
   *
   * @private
   * @throws TableNotFoundError if the file does not exist.
   */
  private readFile(tableName: string): string {
    const content = this.reader.readTable(tableName);
    if (content === undefined) {
      throw new TableNotFoundError(tableName);
    }
    return content;
  }
}

/**
 * Coerce a CSV string value to the most appropriate SQL type.
 *
 * This is the heart of the type-system bridge between CSV (untyped strings)
 * and SQL (typed values). The function is exported so it can be tested
 * independently and reused if needed.
 *
 * Rules applied in priority order:
 *
 * 1. `""` → `null`   — empty field is SQL NULL
 * 2. `"true"` → `true`   — boolean literal
 * 3. `"false"` → `false`  — boolean literal
 * 4. Integer-like string → `number` (e.g. `"42"` → `42`)
 *    We check `String(asInt) === value` to reject `"42.0"` as an integer.
 * 5. Float-like string → `number` (e.g. `"3.14"` → `3.14`)
 * 6. Anything else → `string`
 *
 * Why check `String(asInt) === value` for integers?
 *   `parseInt("42.5", 10)` returns `42` — it ignores the decimal.
 *   By round-tripping: `String(42) === "42.5"` is false, so "42.5" falls
 *   through to the float branch correctly.
 *
 * @param value - A single CSV field string.
 * @returns The coerced SqlValue (null | boolean | number | string).
 */
export function coerce(value: string): SqlValue {
  // ── NULL ───────────────────────────────────────────────────────────────────
  if (value === "") return null;

  // ── Boolean ────────────────────────────────────────────────────────────────
  // Exact string match (CSV convention: lowercase "true" / "false").
  if (value === "true") return true;
  if (value === "false") return false;

  // ── Integer ────────────────────────────────────────────────────────────────
  // parseInt() can return a valid integer even for "3.14" (it parses up to
  // the first non-digit). We guard against that by round-tripping:
  // if String(parseInt("3.14", 10)) === "3.14" is false, skip this branch.
  const asInt = parseInt(value, 10);
  if (!isNaN(asInt) && String(asInt) === value) return asInt;

  // ── Float ──────────────────────────────────────────────────────────────────
  // parseFloat("3.14") → 3.14; parseFloat("hello") → NaN.
  const asFloat = parseFloat(value);
  if (!isNaN(asFloat)) return asFloat;

  // ── String fallthrough ─────────────────────────────────────────────────────
  return value;
}
