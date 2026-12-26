/**
 * The library takes its host services by injection (CLAUDE.md rules 16-19, see
 * src/host-ports.ts).  This scan keeps `src/` from reaching for them again.  No
 * file is exempt.  The scan is a pure function, checked with planted sources
 * before it is trusted on the real ones.
 */
import { describe, it } from "node:test";
import * as fs from "node:fs";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import { expect } from "../dist/matchers.js";

// What `src/` may import: its own files, plus these two node modules, each only
// in its own `*.host.ts` file.  Anything else, `fs` or `node:child_process`
// under any spelling, is refused without being listed.
const ALLOWED: ReadonlyMap<string, readonly string[]> = new Map([
  ["node:test", ["runner.host.ts"]],
  ["node:async_hooks", ["sabotage.host.ts"]],
]);

// The DOM preload is the one composition point that reads the working
// directory's manifest and loads its sibling (BR05 §7.2). Each allowance is
// for that one file.
// Exactly that file. A pattern, not a string, which would read as loading it.
const isPreload = (name: string): boolean => /^dom-preload\.host\.ts$/.test(name);
const PRELOAD_MODULES: readonly string[] = ["node:fs", "node:path", "node:process", "node:url"];
const PRELOAD_WORDS: readonly string[] = ["process", "import("];

// The core must not reach a host module through a host file either.  Only the
// two composition points may import one.
const WIRING: ReadonlyMap<string, readonly string[]> = new Map([
  ["./runner.host.js", ["index.ts"]],
  ["./sabotage.host.js", ["never-pass.ts"]],
]);

// Host globals need no import, so they are banned as words.  Comments are
// removed first, so prose may use them.  This catches mistakes, not an author
// hiding a name.
const BANNED: readonly [string, RegExp][] = [
  ["console", /\bconsole\b/],
  ["process", /\bprocess\b/],
  ["fetch", /\bfetch\b/],
  ["Date.now", /\bDate\s*\.\s*now\b/],
  ["Math.random", /\bMath\s*\.\s*random\b/],
  ["eval", /\beval\b/],
  ["Function(", /\bFunction\s*\(/],
  ["import(", /\bimport\s*\(/],
  ["require", /\brequire\b/],
];

const parse = (name: string, text: string): ts.SourceFile =>
  ts.createSourceFile(name, text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);

/** Every module a file names in an import, a re-export or a `declare module`. */
function specifiers(file: ts.SourceFile): string[] {
  const found: string[] = [];
  const add = (node: ts.Node | undefined): void => {
    if (node && ts.isStringLiteralLike(node)) found.push(node.text);
  };
  const visit = (node: ts.Node): void => {
    if (ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) add(node.moduleSpecifier);
    else if (ts.isExternalModuleReference(node)) add(node.expression);
    else if (ts.isModuleDeclaration(node)) add(node.name);
    else if (ts.isImportTypeNode(node) && ts.isLiteralTypeNode(node.argument)) add(node.argument.literal);
    ts.forEachChild(node, visit);
  };
  visit(file);
  return found;
}

function violations(sources: ReadonlyMap<string, string>): string[] {
  const found: string[] = [];
  for (const [name, text] of sources) {
    const file = parse(name, text);
    for (const specifier of specifiers(file)) {
      const relative = specifier.startsWith("./") || specifier.startsWith("../");
      const allowed = relative
        ? !specifier.includes(".host.") || WIRING.get(specifier)?.includes(name) === true
        : ALLOWED.get(specifier)?.includes(name) === true || (isPreload(name) && PRELOAD_MODULES.includes(specifier));
      if (!allowed) found.push(`${name}: import ${specifier}`);
    }
    const stripped = ts.createPrinter({ removeComments: true }).printFile(file);
    for (const [label, pattern] of BANNED) {
      if (pattern.test(stripped) && !(isPreload(name) && PRELOAD_WORDS.includes(label))) found.push(`${name}: ${label}`);
    }
  }
  return found;
}

const SRC = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..", "src");

const realSources = (): Map<string, string> =>
  new Map(
    fs
      .readdirSync(SRC, { recursive: true })
      .map(String)
      .filter((name) => name.endsWith(".ts"))
      .map((name) => [name, fs.readFileSync(path.join(SRC, name), "utf-8")]),
  );

describe("src/ is free of ambient host services", () => {
  it("negative control: each form of reaching a host global is found", () => {
    const forms: [string, string, string][] = [
      ["dot.ts", "const v = process.env.CI;", "process"],
      ["optional.ts", "const v = globalThis.process?.env?.CI;", "process"],
      ["optional-bare.ts", "const v = process?.env;", "process"],
      ["index.ts", 'const v = process["env"];', "process"],
      ["global.ts", "const p = globalThis.process;", "process"],
      ["quoted.ts", 'const p = globalThis["process"];', "process"],
      ["destructure.ts", "const { process: p } = globalThis;", "process"],
      ["shorthand.ts", "const { env } = process;", "process"],
      ["cast.ts", "const v = (globalThis as unknown as { process?: { env?: string } }).process?.env;", "process"],
      ["import.ts", 'import p from "node:process";', "import node:process"],
      ["log.ts", "console.log(1);", "console"],
      ["log-optional.ts", "globalThis.console?.log(1);", "console"],
      ["fs.ts", 'import * as fs from "node:fs";', "import node:fs"],
      ["bare-fs.ts", 'import { readFileSync } from "fs";', "import fs"],
      ["spawn.ts", 'import { spawnSync } from "node:child_process";', "import node:child_process"],
      ["bare-spawn.ts", 'import { spawnSync } from "child_process";', "import child_process"],
      ["reexport.ts", 'export * from "node:net";', "import node:net"],
      ["import-equals.ts", 'import os = require("node:os");', "import node:os"],
      ["import-type.ts", 'type S = import("node:http").Server;', "import node:http"],
      ["package.ts", 'import x from "left-pad";', "import left-pad"],
      ["misplaced.ts", 'import { it } from "node:test";', "import node:test"],
      ["runner.ts", 'import nodeTest from "node:test";', "import node:test"],
      ["sabotage.ts", 'import { createHook } from "node:async_hooks";', "import node:async_hooks"],
      ["matchers.ts", 'import { it } from "./runner.host.js";', "import ./runner.host.js"],
      ["harness.ts", 'export * from "./sabotage.host.js";', "import ./sabotage.host.js"],
      ["hooks.ts", 'import { createHook } from "node:async_hooks";', "import node:async_hooks"],
      ["fetch.ts", 'void fetch("http://x");', "fetch"],
      ["clock.ts", "const t = Date.now();", "Date.now"],
      ["random.ts", "const r = Math.random();", "Math.random"],
      ["eval.ts", 'eval("1");', "eval"],
      ["function.ts", 'const f = new Function("return 1");', "Function("],
      ["dynamic.ts", 'const m = await import("./x.js");', "import("],
      ["require.ts", 'const m = require("x");', "require"],
      // A `//` inside a string or regex must not hide what follows it.
      ["after-string.ts", 'const u = "http://x"; const v = process.env;', "process"],
      ["after-regex.ts", "const r = /[/]*'/; console.log(r);", "console"],
      // The preload's allowances reach no further than themselves.
      ["dom-preload.x.ts", 'import { readFileSync } from "node:fs";', "import node:fs"],
      ["dom-preload.x.ts", 'import { spawnSync } from "node:child_process";', "import node:child_process"],
      ["dom-preload.x.ts", "console.log(1);", "console"],
      ["dom-realm.ts", "const v = process.cwd();", "process"],
      ["dom-realm.ts", 'import { readFileSync } from "node:fs";', "import node:fs"],
    ];
    for (const [name, text, label] of forms) {
      expect(violations(new Map([[name, text]]))).toContain(`${name}: ${label}`);
    }
  });

  it("relative imports and the two allowed modules in their own files pass", () => {
    const fine = new Map([
      ["runner.host.ts", 'import nodeTest from "node:test";\nimport { x } from "./x.js";\nisMockFunction(x);'],
      ["sabotage.host.ts", 'import { createHook } from "node:async_hooks";'],
      ["index.ts", 'export * from "./runner.host.js";'],
      ["never-pass.ts", 'import { asyncHost } from "./sabotage.host.js";'],
    ]);
    expect(violations(fine)).toEqual([]);
  });

  it("comments and longer words are not hits", () => {
    const clean = "// process.env and console.log\n/** the process */\nexport const processes = 1; // process";
    expect(violations(new Map([["clean.ts", clean]]))).toEqual([]);
  });

  it("negative control: a console.log planted in a real source is found", () => {
    const sources = realSources();
    sources.set("harness.ts", `${sources.get("harness.ts")}\nconsole.log("x");\n`);
    expect(violations(sources)).toEqual(["harness.ts: console"]);
  });

  it("the real sources mention none of them", () => {
    const sources = realSources();
    expect(sources.has("harness.ts")).toBe(true);
    expect(violations(sources)).toEqual([]);
  });
});
