/**
 * Self-test of `TF_SABOTAGE=never-pass` (src/sabotage.ts).
 *
 * The mode is read once per process, so every check runs a specimen suite in a
 * child `node --test` and reads its TAP.  The last two cases are negative
 * controls: they break a copy of the built package and require the same checks
 * to notice.
 */
import { describe, it } from "node:test";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import process from "node:process";
import { spawnSync } from "node:child_process";
import { fileURLToPath, pathToFileURL } from "node:url";
import { expect } from "../dist/matchers.js";
import { Ctx } from "../dist/harness.js";
import { ASSERTED_MARKER, NO_ASSERTION_MARKER } from "../dist/sabotage.js";

const PACKAGE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

interface Run {
  status: number | null;
  /** Result of each leaf specimen, by name. */
  results: Map<string, "ok" | "not ok">;
  /** Full names the two diagnostics reported. */
  asserted: string[];
  unasserted: string[];
  /** The raw marker lines, as node wrote them. */
  markerLines: string[];
  stderr: string;
}

function run(command: string[], sabotage?: string): Run {
  const env: Record<string, string | undefined> = { ...process.env };
  delete env.NODE_TEST_CONTEXT;
  delete env.TF_SABOTAGE;
  if (sabotage !== undefined) env.TF_SABOTAGE = sabotage;
  const child = spawnSync(process.execPath, command, { encoding: "utf-8", env });

  const results = new Map<string, "ok" | "not ok">();
  const asserted: string[] = [];
  const unasserted: string[] = [];
  const markerLines: string[] = [];
  const kinds = [
    [ASSERTED_MARKER, asserted],
    [NO_ASSERTION_MARKER, unasserted],
  ] as const;
  for (const line of String(child.stdout).split("\n")) {
    const result = /^\s*(ok|not ok) \d+ - ((?:asserts|empty|swallows): .*?)(?: # (?:TODO|SKIP).*)?$/.exec(line);
    if (result) results.set(result[2], result[1] as "ok" | "not ok");
    const wire = line.trim();
    for (const [marker, names] of kinds) {
      if (!wire.startsWith(`# ${marker} `)) continue;
      markerLines.push(wire);
      // Undo node's TAP escaping of `\` and `#`, then read the JSON string.
      const json = wire.slice(marker.length + 3).replace(/\\([\\#])/g, "$1");
      names.push(JSON.parse(json) as string);
    }
  }
  return { status: child.status, results, asserted, unasserted, markerLines, stderr: String(child.stderr) };
}

function specimen(root: string, file: string, sabotage?: string): Run {
  const target = path.join(root, "tests", "fixtures", "never-pass", file);
  return run(["--experimental-strip-types", "--test", "--test-reporter=tap", target], sabotage);
}

/** What a judge would hold against a `never-pass` run of the specimens. */
function problems(root: string): string[] {
  const found: string[] = [];
  for (const file of ["suite.ts", "matchers.ts"]) {
    const sabotaged = specimen(root, file, "never-pass");
    if (sabotaged.status === 0) found.push(`${file}: exit 0`);
    if (sabotaged.results.size === 0) found.push(`${file}: no results`);
    for (const [name, result] of sabotaged.results) {
      const wanted = name.startsWith("asserts:") ? "not ok" : "ok";
      if (result !== wanted) found.push(`${file}: ${name} reported ${result}`);
      const marked = sabotaged.asserted.some((full) => full.endsWith(name));
      if (marked === name.startsWith("empty:")) found.push(`${file}: ${name} asserted=${marked}`);
    }
  }
  return found;
}

const UNASSERTED = [
  "specimens > empty: callback style",
  "specimens > empty: no body",
  "specimens > empty: nothing",
  "specimens > empty: only calls expect()",
];

/** Copy the built package and specimens, then plant a fault in one module. */
function mutant(module: string, from: string, to: string): string {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "tb-mutant-"));
  fs.cpSync(path.join(PACKAGE, "dist"), path.join(root, "dist"), { recursive: true });
  fs.cpSync(path.join(PACKAGE, "tests", "fixtures"), path.join(root, "tests", "fixtures"), { recursive: true });
  fs.writeFileSync(path.join(root, "package.json"), '{"type":"module"}');
  const file = path.join(root, "dist", module);
  const source = fs.readFileSync(file, "utf-8");
  if (!source.includes(from)) throw new Error(`mutation target not found in ${module}`);
  fs.writeFileSync(file, source.replace(from, to));
  return root;
}

describe("never-pass sabotage mode (P19)", () => {
  it("normal mode: every specimen passes and nothing is reported", () => {
    for (const file of ["suite.ts", "matchers.ts"]) {
      for (const sabotage of [undefined, "none", "never_pass"]) {
        const normal = specimen(PACKAGE, file, sabotage);
        expect(normal.status).toBe(0);
        expect(normal.unasserted).toEqual([]);
        expect([...normal.results.values()]).not.toContain("not ok");
        expect(normal.results.size).toBeGreaterThan(10);
      }
    }
  });

  it("every asserting test fails, and only those", () => {
    expect(problems(PACKAGE)).toEqual([]);
  });

  it("names exactly the tests that reached no assertion", () => {
    const sabotaged = specimen(PACKAGE, "suite.ts", "never-pass");
    expect([...sabotaged.unasserted].sort()).toEqual(UNASSERTED);
    expect(specimen(PACKAGE, "matchers.ts", "never-pass").unasserted).toEqual([]);
  });

  // Each control keeps one witness that MUST be reported as asserted, so none of
  // them can pass just because no marker is being written.
  for (const [file, what] of [
    ["node-before-each.ts", "a node:test beforeEach"],
    ["async-describe.ts", "an assertion after await in describe"],
    ["shared-fixture.ts", "a module-level fixture awaited from before"],
    ["todo-skip.ts", "todo and skip"],
  ]) {
    it(`no asserted marker from ${what}`, () => {
      const sabotaged = specimen(PACKAGE, file, "never-pass");
      expect(sabotaged.asserted).toEqual(["asserts: witness"]);
    });
  }

  it("subtests and subtest hooks do not count for the parent body", () => {
    const sabotaged = specimen(PACKAGE, "subtests.ts", "never-pass");
    expect([...sabotaged.asserted].sort()).toEqual([
      "asserts: itself as well as in a subtest",
      "asserts: witness",
    ]);
  });

  it("callback style, replaced context methods and odd names are reported exactly", () => {
    const sabotaged = specimen(PACKAGE, "markers.ts", "never-pass");
    const odd = "asserts: odd # name \\ \u2028 and \u2029 end";
    expect([...sabotaged.asserted].sort()).toEqual(
      [
        "asserts: callback assertion before done",
        "asserts: odd # name \\ \u2028 and \u2029 end",
        "asserts: replaces t.diagnostic and t.name",
        "asserts: witness",
      ].sort(),
    );
    expect(sabotaged.unasserted).toEqual(["empty: callback throws before done"]);
    const line = sabotaged.markerLines.find((l) => l.includes("odd"));
    expect(sabotaged.asserted).toContain(odd);
    expect(line).toBe(`# ${ASSERTED_MARKER} "asserts: odd \\# name \\\\\\\\ \\\\u2028 and \\\\u2029 end"`);
  });

  it("the sabotage switch is not reachable through the public exports", async () => {
    const api = (await import("../dist/index.js")) as Record<string, unknown>;
    expect(api.ASSERTED_MARKER).toBe(ASSERTED_MARKER);
    expect(api.NEVER_PASS).toBeUndefined();
    expect(api.NEVER_PASS_MESSAGE).toBeUndefined();
    const hidden = "@coding-adventures/test-bootstrap/sabotage";
    await expect(import(hidden)).rejects.toThrow("is not defined by");
  });

  it("negative control: a marker that claims everything is caught", () => {
    const root = mutant("sabotage.js", "if (scope.assertions === 0)", "if (false)");
    try {
      expect(problems(root)).toContain("suite.ts: empty: nothing asserted=true");
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });

  it("negative control: a never-pass that does nothing is caught", () => {
    const root = mutant("sabotage.js", '=== "never-pass"', '=== "disabled"');
    try {
      const found = problems(root);
      expect(found).toContain("suite.ts: exit 0");
      expect(found).toContain("suite.ts: asserts: equality reported ok");
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });

  it("negative control: matchers that ignore sabotage are caught", () => {
    const root = mutant("matchers.js", "if (assertionMustFail()) {", "if (false) {");
    try {
      expect(problems(root)).toContain("matchers.ts: asserts: toBe reported ok");
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });

  it("the Level 0 Ctx checks are untouched in this (normal) process", () => {
    const ctx = new Ctx(0n, false);
    expect(ctx.errorIs("x", "x").status).toBe("pass");
  });

  it("Level 0 Ctx checks fail under never-pass", () => {
    const script = `
      import { Ctx } from ${JSON.stringify(pathToFileURL(path.join(PACKAGE, "dist", "harness.js")).href)};
      const ctx = new Ctx(0n, false);
      const one = { kind: "int", text: "1" };
      console.log(ctx.deepEqual(one, one).status, ctx.errorIs("x", "x").status);
    `;
    const env = { ...process.env, TF_SABOTAGE: "never-pass" };
    const child = spawnSync(process.execPath, ["--input-type=module", "-e", script], { encoding: "utf-8", env });
    expect(String(child.stdout).trim()).toBe("fail fail");
  });

  it("CLI: --sabotage never-pass applies to test files, other modes are refused", () => {
    const cli = path.join(PACKAGE, "bin", "cli.mjs");
    const file = path.join(PACKAGE, "tests", "fixtures", "never-pass", "suite.ts");
    expect(run([cli, file]).status).toBe(0);
    const sabotaged = run([cli, "--sabotage", "never-pass", file]);
    expect(sabotaged.status).toBe(1);
    expect(sabotaged.unasserted.length).toBe(UNASSERTED.length);
    for (const mode of ["always-pass", "invert", "timeout", "crash"]) {
      const refused = run([cli, "--sabotage", mode, file]);
      expect(refused.status).toBe(2);
      expect(refused.results.size).toBe(0);
      expect(refused.stderr).toContain("does not apply to test files");
    }
  });
});
