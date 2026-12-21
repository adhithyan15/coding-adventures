/**
 * Title formatting for parameterised tests (`it.each`).
 *
 * Two styles, as in Vitest/Jest:
 *   * printf style for array rows:   "adds %d and %d" with row [1, 2]
 *       %s String  %d number  %i integer  %f float  %j JSON  %o %O %p inspect
 *       %# row index (0-based)   %% literal percent
 *   * `$key` style for object rows:  "adds $a and $b.c" with row {a: 1, b: {c: 2}}
 *
 * Pure functions: no I/O, so they are directly unit-testable.
 */
import { formatValue } from "./equality.js";

function quote(v: unknown): string {
  return typeof v === "string" ? `'${v}'` : formatValue(v);
}

function lookup(row: unknown, dotted: string): unknown {
  let cur: unknown = row;
  for (const k of dotted.split(".")) {
    if (cur === null || cur === undefined) return undefined;
    cur = (cur as Record<string, unknown>)[k];
  }
  return cur;
}

export function formatTitle(template: string, row: unknown, index: number): string {
  const isObjectRow = typeof row === "object" && row !== null && !Array.isArray(row);
  if (isObjectRow) {
    return template
      .replace(/\$#/g, String(index))
      .replace(/\$([A-Za-z_][\w]*(?:\.[A-Za-z_][\w]*)*)/g, (_m, key: string) => quote(lookup(row, key)));
  }
  const args: unknown[] = Array.isArray(row) ? row : [row];
  let next = 0;
  return template.replace(/%([sdifjoOp#%])/g, (_m, spec: string) => {
    if (spec === "%") return "%";
    if (spec === "#") return String(index);
    if (next >= args.length) return `%${spec}`;
    const v = args[next++];
    switch (spec) {
      case "s":
        return typeof v === "string" ? v : formatValue(v);
      case "d":
        if (typeof v === "symbol") return formatValue(v);
        return typeof v === "bigint" ? `${v}` : String(Number(v));
      case "i":
        if (typeof v === "symbol") return formatValue(v);
        return typeof v === "bigint" ? `${v}` : String(Math.trunc(Number(v)));
      case "f":
        if (typeof v === "symbol") return formatValue(v);
        return String(parseFloat(String(v)));
      case "j":
        return formatValue(v);
      default:
        return formatValue(v);
    }
  });
}

/**
 * Turn a tagged-template table into object rows:
 *   each`
 *     a    | b    | expected
 *     ${1} | ${2} | ${3}
 *   `
 */
export function templateRows(strings: readonly string[], values: readonly unknown[]): Record<string, unknown>[] {
  const headings = strings[0]
    .split("|")
    .map((h) => h.trim())
    .filter((h) => h.length > 0);
  if (headings.length === 0 || values.length % headings.length !== 0) {
    throw new TypeError("each`table`: the number of values must be a multiple of the number of headings");
  }
  const rows: Record<string, unknown>[] = [];
  for (let i = 0; i < values.length; i += headings.length) {
    const row: Record<string, unknown> = {};
    headings.forEach((h, j) => {
      row[h] = values[i + j];
    });
    rows.push(row);
  }
  return rows;
}
