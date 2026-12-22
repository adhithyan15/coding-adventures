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
  const BYPASSES = [
    "Function('return this')()",
    "self.x = 1",
    "document['cookie']",
    "const d = document",
    'import { a } from "fs";',
    'import "node:fs";',
    'export * from "fs";',
    'export { readFile } from "node:fs";',
    'import fs = require("fs");',
    'await import("node:fs")',
    'await import("./other.js")',
    'const t: typeof import("node:fs") = 1;',
    'type F = import("fs").Stats;',
    'interface I { f: import("fs").Stats }',
    'import { a } from "../tests/helper.js";',
    'import { a } from "./../../x.js";',
    "import.meta.url",
    '/// <reference types="node" />\nconst a = 1;',
    "(0, eval)(x)",
    'const u = "http://x"; window.location = u;',
    'const s = "/*"; window.x = 1; const t = "*/";',
    "process['env']",
    "Date.now()",
    "Math.random()",
    "Math['random']()",
    "const m = Math; m.random()",
    "const { random } = Math;",
    "setTimeout(f)",
    "setInterval(f, 1)",
    "queueMicrotask(f)",
    "crypto.getRandomValues(a)",
    "performance.now()",
    "console.log(1)",
    "globalThis.x = 1",
    "require('fs')",
    "fetch('/x')",
    "new HTMLElement()",
    "class C extends HTMLElement {}",
    "const o = { document };",
    "export { window };",
    "export default window;",
    "declare const window: any; window.x = 1;",
    "declare global { interface Window { x: 1 } }",
    'declare module "fs" {}',
    "(() => 0).constructor('return this')()",
    "[]['constructor']",
    "const { constructor: F } = () => 0;",
    "({}).__proto__",
    "type Date = string; Date.now()",
    "Reflect.get(a, 'b')",
    "const s = 'unterminated",
  ];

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
      "export const all = [Object.freeze(shape), renamed, walk, Problem, undefined, Infinity, new DomInputError()];",
    ].join("\n");
    assert.deepEqual(ambientViolations(clean, "nested/sample.ts"), []);
  });
});
