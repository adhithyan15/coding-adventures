/**
 * cwe-matrix.test.ts -- the CWE list, checked against the tests it cites
 * ======================================================================
 *
 * `cwe-matrix.json` lists each weakness class the package is checked
 * against. A "tested" row names its evidence as [test file, exact test
 * title]; an "excluded" row gives the reason no test applies. This file
 * makes that list impossible to let rot:
 *
 *   1. every cited test exists, by its exact title, in the named file --
 *      renaming or deleting a test fails here until the matrix is updated;
 *   2. the contract README's CWE matrix and this list name the same CWEs;
 *   3. two source guards are the evidence for the classes that need a
 *      host capability (files, processes, databases, deserialisers, code
 *      loading) and for regular-expression denial of service. Each guard
 *      is shown to fail on a planted defect (a negative control).
 *
 * "Proven to the best of our abilities" means this: every row has a test
 * that fails when the defect is planted, plus fuzzing, a SAT cross-check
 * and independent red-team rounds. It is not a formal proof.
 */

import { readFileSync, readdirSync } from "node:fs";
import { describe, expect, it } from "@coding-adventures/test-bootstrap";

interface Row {
  cwe: number;
  name: string;
  status: "tested" | "excluded";
  evidence?: [string, string][];
  reason?: string;
}

const TESTS = new URL("./", import.meta.url);
const SRC = new URL("../../../../packages/typescript/directed-graph/src/", import.meta.url);
const README = new URL("../../../../specs/contracts/directed-graph/README.md", import.meta.url);
const matrix = JSON.parse(readFileSync(new URL("cwe-matrix.json", TESTS), "utf8")) as { rows: Row[] };

/** The exact titles of every `it(...)` in a test file. */
function titles(file: string): Set<string> {
  const text = readFileSync(new URL(`${file}.test.ts`, TESTS), "utf8");
  const found = new Set<string>();
  for (const match of text.matchAll(/\bit\(\s*(["`])((?:\\.|(?!\1)[^\\])*)\1/g)) {
    found.add(match[2].replace(/\\(.)/g, "$1"));
  }
  return found;
}

/** Every CWE number mentioned in the README's "## CWE matrix" section. */
function readmeCwes(text: string): Set<number> {
  const start = text.indexOf("\n## CWE matrix");
  if (start < 0) throw new Error("the contract README has no CWE matrix section");
  const next = text.indexOf("\n## ", start + 1);
  const section = text.slice(start, next < 0 ? undefined : next);
  const found = new Set<number>();
  for (const cell of section.matchAll(/CWE-([0-9][0-9, /]*)/g)) {
    for (const n of cell[1].split(/[ ,/]+/)) if (n !== "") found.add(Number(n));
  }
  return found;
}

describe("the CWE matrix", () => {
  it("cites only tests that exist, by their exact titles", () => {
    const missing: string[] = [];
    const cache = new Map<string, Set<string>>();
    for (const row of matrix.rows) {
      for (const [file, title] of row.evidence ?? []) {
        if (!cache.has(file)) cache.set(file, titles(file));
        if (!cache.get(file)?.has(title)) missing.push(`CWE-${row.cwe}: ${file}: ${title}`);
      }
    }
    expect(missing).toEqual([]);
  });

  it("gives every tested row evidence and every excluded row a reason", () => {
    const bad = matrix.rows.filter((row) =>
      row.status === "tested" ? (row.evidence ?? []).length === 0 : (row.reason ?? "").length < 20,
    );
    expect(bad.map((row) => row.cwe)).toEqual([]);
    expect(new Set(matrix.rows.map((row) => row.cwe)).size).toBe(matrix.rows.length);
  });

  it("names the same CWEs as the contract README", () => {
    const json = matrix.rows.map((row) => row.cwe).sort((a, b) => a - b);
    const readme = [...readmeCwes(readFileSync(README, "utf8"))].sort((a, b) => a - b);
    expect(readme).toEqual(json);
  });

  it("would notice a renamed test and a missing README row (negative controls)", () => {
    expect(titles("cwe-matrix").has("cites only tests that exist, by their exact titles")).toBe(true);
    expect(titles("cwe-matrix").has("cites only tests that exist")).toBe(false);
    expect([...readmeCwes("x\n## CWE matrix\n| CWE-22, 78 / 89 | a |\n| CWE-1321 | b |\n## Next\nCWE-7")])
      .toEqual([22, 78, 89, 1321]);
  });
});

// ---------------------------------------------------------------------------
// Source guards

const SOURCES = readdirSync(SRC).filter((name) => name.endsWith(".ts"));

/** Comments removed, so prose about `eval` or `process` does not count. */
function code(text: string): string {
  return text.replace(/\/\*[\s\S]*?\*\//g, "").replace(/(^|[^:\\])\/\/.*$/gm, "$1");
}

/** Every reach for a host capability or for loading code. */
function hostReaches(text: string): string[] {
  const body = code(text);
  const found: string[] = [];
  for (const m of body.matchAll(/\bfrom\s+["']([^"']+)["']/g)) {
    if (!/^\.\/[a-z-]+\.js$/.test(m[1])) found.push(`import ${m[1]}`);
  }
  const banned =
    /\b(require|eval|Function|import|fetch|process|globalThis|Buffer|setTimeout|setInterval|queueMicrotask|WebAssembly|XMLHttpRequest|WebSocket|Deno|Bun)\b\s*[.(]/g;
  for (const m of body.matchAll(banned)) found.push(m[0].replace(/\s+/g, ""));
  return found;
}

/** Every regular-expression literal that is not one character class, a
 * union of character classes, or fixed text -- shapes that cannot backtrack. */
function riskyRegexes(text: string): string[] {
  const safe = /^\/(?:\[(?:\\.|[^\]\\])*\](?:\|\[(?:\\.|[^\]\\])*\])*|[A-Za-z0-9 ]+)\/[gimsuy]*$/;
  const found: string[] = [];
  for (const m of code(text).matchAll(/(?<=[(=,:]\s*|\breturn\s+)\/(?![*/])(?:\\.|\[(?:\\.|[^\]\\])*\]|[^/\\\n[])+\/[gimsuy]*/g)) {
    if (!safe.test(m[0])) found.push(m[0]);
  }
  return found;
}

describe("source guard: no host capability (CWE-22, 78, 89, 94, 502)", () => {
  it("the package imports only its own modules and touches no host API", () => {
    expect(SOURCES.length).toBe(7);
    for (const file of SOURCES) {
      expect(`${file}: ${hostReaches(readFileSync(new URL(file, SRC), "utf8")).join(", ")}`).toBe(`${file}: `);
    }
  });

  it("catches a planted file import, eval and process access (negative control)", () => {
    const planted = 'import { readFileSync } from "node:fs";\nconst x = eval ("1");\nprocess.exit(1);\n// eval( in a comment is fine\n';
    expect(hostReaches(planted)).toEqual(["import node:fs", "eval(", "process."]);
    expect(hostReaches('import { a } from "./graph.js";')).toEqual([]);
  });
});

describe("source guard: no backtracking regular expression (CWE-1333)", () => {
  it("every regular expression in the package is a single character class or fixed text", () => {
    let seen = 0;
    for (const file of SOURCES) {
      const text = readFileSync(new URL(file, SRC), "utf8");
      seen += [...code(text).matchAll(/\/\[/g)].length;
      expect(`${file}: ${riskyRegexes(text).join(" ")}`).toBe(`${file}: `);
    }
    expect(seen).toBeGreaterThan(4); // the scan found the package's regexes
  });

  it("catches a nested or anchored quantifier (negative control)", () => {
    expect(riskyRegexes('const a = /^(a+)+$/;\nx.replace(/ +$/g, "");\nconst ok = /[\\\\|,]/g;')).toEqual([
      "/^(a+)+$/",
      "/ +$/g",
    ]);
  });
});
