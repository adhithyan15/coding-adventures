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

// `process` and `console` are banned as words, in whatever way they are reached:
// `process.env`, `process?.env`, `process["env"]`, `globalThis.process`,
// `const { process: p } = globalThis`.  Comments are removed first, so prose may
// use the words.  This catches mistakes, not an author hiding a name.
const BANNED: readonly [string, RegExp][] = [
  ["console", /\bconsole\b/],
  ["process", /\bprocess\b/],
  ["node:fs", /node:fs\b/],
  ["node:child_process", /node:child_process\b/],
];

/** The source as TypeScript parses it, printed without its comments. */
function code(name: string, text: string): string {
  const file = ts.createSourceFile(name, text, ts.ScriptTarget.Latest, false, ts.ScriptKind.TS);
  return ts.createPrinter({ removeComments: true }).printFile(file);
}

function violations(sources: ReadonlyMap<string, string>): string[] {
  const found: string[] = [];
  for (const [name, text] of sources) {
    const stripped = code(name, text);
    for (const [label, pattern] of BANNED) {
      if (pattern.test(stripped)) found.push(`${name}: ${label}`);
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
      ["import.ts", 'import p from "node:process";', "process"],
      ["log.ts", "console.log(1);", "console"],
      ["log-optional.ts", "globalThis.console?.log(1);", "console"],
      ["fs.ts", 'import * as fs from "node:fs";', "node:fs"],
      ["spawn.ts", 'import { spawnSync } from "node:child_process";', "node:child_process"],
      // A `//` inside a string or regex must not hide what follows it.
      ["after-string.ts", 'const u = "http://x"; const v = process.env;', "process"],
      ["after-regex.ts", "const r = /[/]*'/; console.log(r);", "console"],
    ];
    for (const [name, text, label] of forms) {
      expect(violations(new Map([[name, text]]))).toContain(`${name}: ${label}`);
    }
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
