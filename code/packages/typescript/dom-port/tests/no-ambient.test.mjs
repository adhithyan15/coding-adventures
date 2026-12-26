// BR04 §3 rule 1 and CLAUDE.md rules 16-20: the package's own source never
// names an ambient DOM or host global, and never imports a host module.
// CWE-693: the check itself must not be easy to walk around. The rules are in
// ambient-check.mjs.
//
// This test reads files, which the library itself never does: a test is an
// application boundary and may use node:fs.
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { ambientViolations } from "./ambient-check.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const src = join(here, "..", "src");

describe("no ambient authority in src/", () => {
  const files = readdirSync(src, { recursive: true }).filter((name) => !statSync(join(src, name)).isDirectory());

  it("finds the source files, all of them TypeScript (the check is not vacuous)", () => {
    assert.ok(files.length >= 6, files.join(","));
    assert.deepEqual(files.filter((name) => !name.endsWith(".ts")), []);
  });

  for (const name of files) {
    it(`${name} names no ambient global or host module`, () => {
      assert.deepEqual(ambientViolations(readFileSync(join(src, name), "utf8"), name), []);
    });
  }
});

describe("CWE-693: negative controls, every bypass shape is flagged", () => {
  // The samples are data, kept as JSON: several are the very writes to shared
  // objects that the repository's no-monkey-patching check looks for in code.
  const BYPASSES = JSON.parse(readFileSync(join(here, "fixtures", "ambient-bypasses.json"), "utf8"));

  it("has its samples (the check is not vacuous)", () => {
    assert.ok(BYPASSES.length >= 80, String(BYPASSES.length));
  });

  for (const sample of BYPASSES) {
    it(`flags ${JSON.stringify(sample)}`, () => {
      // Declare the incidental free names, so the shape under test is the
      // only thing that can be flagged.
      const prelude = "const f: any = 0, a: any = 0, x: any = 0;\n";
      const text = sample.startsWith("///") || sample.includes("unterminated") ? sample : prelude + sample;
      assert.notDeepEqual(ambientViolations(text), [], sample);
    });
  }

  it("a clean sample passes", () => {
    const clean = [
      "// window and document are only mentioned in a comment",
      'import { DomInputError } from "./errors.js";',
      'import type { DomPort } from "../port.js";',
      'export { DomInputError };',
      'export * from "./budget.js";',
      "declare const brand: unique symbol;",
      "export interface Handle { readonly [brand]: true; window: string; document(): void }",
      "export type Win = Window | typeof document;",
      'const words = "window.fetch(process.env) /* eval */";',
      "const table = new Map<string, number>([[words, Math.max(1, Number.NaN)]]);",
      "const shape = { window: 1, document: table, constructor: 2 };",
      "const { window: renamed } = shape;",
      "class Problem extends Error implements Handle { constructor(readonly window: string) { super(window); } }",
      "function walk(document: number, ...rest: number[]) { label: for (const self of rest) continue label; return document; }",
      "class Box {}",
      "const run = Reflect.apply;",
      "Object.freeze(Box.prototype);",
      "const plain = Object.getPrototypeOf(shape) === Object.prototype || Array.prototype !== shape;",
      "const made = [new Set<number>(), String(1), Array.isArray(shape), shape instanceof Map, plain];",
      "function over(a: number): void; function over(a: number) {}",
      'const text = "a constructor of prototypes";',
      "export const all = [Object.freeze(shape), renamed, walk, Problem, undefined, Infinity, new DomInputError(), Box, made, over, text, run];",
    ].join("\n");
    assert.deepEqual(ambientViolations(clean, "nested/sample.ts"), []);
  });
});
