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
import { expect } from "../dist/matchers.js";

// A dot followed by a name, so that prose ending in "process." is not a hit.
const BANNED: readonly [string, RegExp][] = [
  ["console.", /\bconsole\.\w/],
  ["process.", /\bprocess\.\w/],
  ["node:fs", /node:fs\b/],
  ["node:child_process", /node:child_process\b/],
  ["node:process", /node:process\b/],
];

function violations(sources: ReadonlyMap<string, string>): string[] {
  const found: string[] = [];
  for (const [name, text] of sources) {
    for (const [label, pattern] of BANNED) {
      if (pattern.test(text)) found.push(`${name}: ${label}`);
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
  it("negative control: each banned mention is found", () => {
    const planted = new Map([
      ["a.ts", "console.log(line);"],
      ["b.ts", "const v = process.env.X;"],
      ["c.ts", 'import * as fs from "node:fs";'],
      ["d.ts", 'import { spawnSync } from "node:child_process";'],
      ["e.ts", 'import p from "node:process";'],
      ["clean.ts", "// one per process.\nexport const one = 1;"],
    ]);
    expect(violations(planted)).toEqual([
      "a.ts: console.",
      "b.ts: process.",
      "c.ts: node:fs",
      "d.ts: node:child_process",
      "e.ts: node:process",
    ]);
  });

  it("negative control: a console.log planted in a real source is found", () => {
    const sources = realSources();
    sources.set("harness.ts", `${sources.get("harness.ts")}\nconsole.log("x");\n`);
    expect(violations(sources)).toEqual(["harness.ts: console."]);
  });

  it("the real sources mention none of them", () => {
    const sources = realSources();
    expect(sources.has("harness.ts")).toBe(true);
    expect(violations(sources)).toEqual([]);
  });
});
