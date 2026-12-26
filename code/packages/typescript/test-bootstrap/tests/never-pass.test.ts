/**
 * Self-test of the `never-pass` sabotage mode (src/sabotage.ts).
 *
 * The mode is fixed once per process, so every check runs a specimen suite in a
 * child `node --test` and reads its TAP.  The last two cases are negative
 * controls: they break a copy of the built package and require the same checks
 * to notice.
 *
 * One specimen, the todo-and-skip one, is deliberately stored as data
 * (`todo-skip.ts.txt`).  It is full of disabled tests, which the repository's
 * silent-skip gate (CI-S15) rightly refuses in committed test source.  `stage`
 * writes it out as `.ts` in a temporary directory, where it really runs.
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
  /** Every skipped or todo line, as `status name # DIRECTIVE`, in TAP order. */
  disabled: string[];
  stderr: string;
}

const moduleUrl = (root: string, name: string): string => pathToFileURL(path.join(root, "dist", name)).href;

function node(command: string[], extraEnv: Record<string, string> = {}) {
  const env: Record<string, string | undefined> = { ...process.env, ...extraEnv };
  delete env.NODE_TEST_CONTEXT;
  return spawnSync(process.execPath, command, { encoding: "utf-8", env, cwd: PACKAGE });
}

function run(command: string[], extraEnv: Record<string, string> = {}): Run {
  const child = node(command, extraEnv);

  const results = new Map<string, "ok" | "not ok">();
  const asserted: string[] = [];
  const unasserted: string[] = [];
  const markerLines: string[] = [];
  const disabled: string[] = [];
  const kinds = [
    [ASSERTED_MARKER, asserted],
    [NO_ASSERTION_MARKER, unasserted],
  ] as const;
  for (const line of String(child.stdout).split("\n")) {
    const result = /^\s*(ok|not ok) \d+ - ((?:asserts|empty|swallows): .*?)(?: # (?:TODO|SKIP).*)?$/.exec(line);
    if (result) results.set(result[2], result[1] as "ok" | "not ok");
    const off = /^\s*(ok|not ok) \d+ - (.*? # (?:TODO|SKIP).*)$/.exec(line);
    if (off) disabled.push(`${off[1]} ${off[2].trimEnd()}`);
    const wire = line.trim();
    for (const [marker, names] of kinds) {
      if (!wire.startsWith(`# ${marker} `)) continue;
      markerLines.push(wire);
      // Undo node's TAP escaping of `\` and `#`, then read the JSON string.
      const json = wire.slice(marker.length + 3).replace(/\\([\\#])/g, "$1");
      names.push(JSON.parse(json) as string);
    }
  }
  return { status: child.status, results, asserted, unasserted, markerLines, disabled, stderr: String(child.stderr) };
}

/** Run a specimen file; `preload` is what `--import` names, if anything. */
function specimen(root: string, file: string, preload?: string, extraEnv: Record<string, string> = {}): Run {
  const target = path.join(root, "tests", "fixtures", "never-pass", file);
  const imported = preload === undefined ? [] : ["--import", preload];
  return run(["--experimental-strip-types", ...imported, "--test", "--test-reporter=tap", target], extraEnv);
}

const sabotaged = (root: string, file: string): Run => specimen(root, file, moduleUrl(root, "never-pass.js"));

/** What a judge would hold against a `never-pass` run of the specimens. */
function problems(root: string): string[] {
  const found: string[] = [];
  for (const file of ["suite.ts", "matchers.ts"]) {
    const outcome = sabotaged(root, file);
    if (outcome.status === 0) found.push(`${file}: exit 0`);
    if (outcome.results.size === 0) found.push(`${file}: no results`);
    for (const [name, result] of outcome.results) {
      const wanted = name.startsWith("asserts:") ? "not ok" : "ok";
      if (result !== wanted) found.push(`${file}: ${name} reported ${result}`);
      const marked = outcome.asserted.some((full) => full.endsWith(name));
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

/**
 * Copy the built package and specimens to a temporary directory, turning each
 * `*.ts.txt` specimen into the `.ts` file that node can run.
 */
function stage(): string {
  const root = fs.mkdtempSync(path.join(os.tmpdir(), "tb-mutant-"));
  fs.cpSync(path.join(PACKAGE, "dist"), path.join(root, "dist"), { recursive: true });
  fs.cpSync(path.join(PACKAGE, "tests", "fixtures"), path.join(root, "tests", "fixtures"), { recursive: true });
  fs.writeFileSync(path.join(root, "package.json"), '{"type":"module"}');
  const specimens = path.join(root, "tests", "fixtures", "never-pass");
  for (const name of fs.readdirSync(specimens)) {
    if (name.endsWith(".ts.txt")) fs.renameSync(path.join(specimens, name), path.join(specimens, name.slice(0, -4)));
  }
  return root;
}

/** A staged copy with a fault planted in one built module. */
function mutant(module: string, from: string, to: string): string {
  const root = stage();
  const file = path.join(root, "dist", module);
  const source = fs.readFileSync(file, "utf-8");
  if (!source.includes(from)) throw new Error(`mutation target not found in ${module}`);
  fs.writeFileSync(file, source.replace(from, to));
  return root;
}

/**
 * How `never-pass` reports the todo-and-skip specimen.  A skipped body never
 * runs, so node says `ok`; a todo body runs and fails.  Neither may be marked
 * as asserted, which is what lets a judge count each one as a violation.
 */
const DISABLED = [
  "not ok empty: it.todo # TODO",
  "not ok empty: todo option # TODO",
  "not ok empty: todo reason # TODO later",
  "not ok empty: t.todo() # TODO",
  "not ok empty: t.skip() # SKIP why",
  "ok empty: it.skip # SKIP",
  "ok empty: skip option # SKIP",
  "not ok empty: inside describe.todo # TODO",
  "ok todo suite # TODO",
  "not ok empty: inside an async todo suite # TODO",
  "ok todo option suite # TODO",
];

describe("never-pass sabotage mode (P19)", () => {
  it("normal mode: every specimen passes and nothing is reported", () => {
    for (const file of ["suite.ts", "matchers.ts"]) {
      // No preload means normal mode, whatever the environment says: the
      // library reads none.
      for (const env of [{}, { TF_SABOTAGE: "never-pass" }]) {
        const normal = specimen(PACKAGE, file, undefined, env);
        expect(normal.status).toBe(0);
        expect(normal.asserted).toEqual([]);
        expect(normal.unasserted).toEqual([]);
        expect([...normal.results.values()]).not.toContain("not ok");
        expect(normal.results.size).toBeGreaterThan(10);
      }
    }
  });

  it("the preload is reachable by its package subpath", () => {
    const outcome = specimen(PACKAGE, "suite.ts", "@coding-adventures/test-bootstrap/never-pass");
    expect(outcome.status).toBe(1);
    expect(outcome.results.get("asserts: equality")).toBe("not ok");
    expect(outcome.asserted).toContain("specimens > asserts: equality");
  });

  it("every asserting test fails, and only those", () => {
    expect(problems(PACKAGE)).toEqual([]);
  });

  it("names exactly the tests that reached no assertion", () => {
    const outcome = sabotaged(PACKAGE, "suite.ts");
    expect([...outcome.unasserted].sort()).toEqual(UNASSERTED);
    expect(sabotaged(PACKAGE, "matchers.ts").unasserted).toEqual([]);
  });

  // Each control keeps one witness that MUST be reported as asserted, so none of
  // them can pass just because no marker is being written.
  for (const [file, what] of [
    ["node-before-each.ts", "a node:test beforeEach"],
    ["async-describe.ts", "an assertion after await in describe"],
    ["shared-fixture.ts", "a module-level fixture awaited from before"],
  ]) {
    it(`no asserted marker from ${what}`, () => {
      const outcome = sabotaged(PACKAGE, file);
      expect(outcome.asserted).toEqual(["asserts: witness"]);
    });
  }

  it("no asserted marker from todo and skip", () => {
    const root = stage();
    try {
      const outcome = sabotaged(root, "todo-skip.ts");
      expect(outcome.status).toBe(1);
      expect(outcome.asserted).toEqual(["asserts: witness"]);
      expect(outcome.disabled).toEqual(DISABLED);
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });

  it("negative control: a specimen whose skip is re-enabled is noticed", () => {
    const root = stage();
    try {
      const file = path.join(root, "tests", "fixtures", "never-pass", "todo-skip.ts");
      const source = fs.readFileSync(file, "utf-8");
      const enabled = source.replace(/^it\.skip\b/m, "it");
      expect(enabled === source).toBe(false);
      fs.writeFileSync(file, enabled);
      const outcome = sabotaged(root, "todo-skip.ts");
      expect(outcome.asserted).toContain("empty: it.skip");
      expect(outcome.disabled).toEqual(DISABLED.filter((line) => line !== "ok empty: it.skip # SKIP"));
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
  });

  it("subtests and subtest hooks do not count for the parent body", () => {
    const outcome = sabotaged(PACKAGE, "subtests.ts");
    expect([...outcome.asserted].sort()).toEqual([
      "asserts: itself as well as in a subtest",
      "asserts: witness",
    ]);
  });

  it("callback style, replaced context methods and odd names are reported exactly", () => {
    const outcome = sabotaged(PACKAGE, "markers.ts");
    const odd = "asserts: odd # name \\ \u2028 and \u2029 end";
    expect([...outcome.asserted].sort()).toEqual(
      [
        "asserts: callback assertion before done",
        "asserts: odd # name \\ \u2028 and \u2029 end",
        "asserts: replaces t.diagnostic and t.name",
        "asserts: witness",
      ].sort(),
    );
    expect(outcome.unasserted).toEqual(["empty: callback throws before done"]);
    const line = outcome.markerLines.find((l) => l.includes("odd"));
    expect(outcome.asserted).toContain(odd);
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

  /** `not ok` lines for the stand-in test, and node's own count of failures. */
  const throwing = (root: string, file: string, sabotage: boolean) => {
    const target = path.join(root, "tests", "fixtures", "never-pass", file);
    const preload = sabotage ? ["--import", moduleUrl(root, "never-pass.js")] : [];
    const child = node(["--experimental-strip-types", ...preload, "--test", "--test-reporter=tap", target]);
    const out = String(child.stdout);
    return {
      status: child.status,
      failed: Number(/^# fail (\d+)$/m.exec(out)?.[1]),
      stoodIn: out.split("\n").filter((line) => /^\s*not ok \d+ - describe body threw$/.test(line)).length,
    };
  };

  it("a describe body that throws fails the run, in both modes", () => {
    for (const sabotage of [false, true]) {
      // Alone, before any test is registered: the case node:test lets exit 0.
      expect(throwing(PACKAGE, "describe-throws-empty.ts", sabotage)).toEqual({ status: 1, failed: 1, stoodIn: 1 });
      const many = throwing(PACKAGE, "describe-throws.ts", sabotage);
      expect([many.status, many.stoodIn]).toEqual([1, 6]);
      expect(many.failed).toBeGreaterThanOrEqual(6);
    }
  });

  it("negative control: without the catch, the run exits 0", () => {
    const root = mutant("runner.js", "failOnThrow(guarded, failed)", "guarded");
    try {
      expect(throwing(root, "describe-throws-empty.ts", false)).toEqual({ status: 0, failed: 0, stoodIn: 0 });
    } finally {
      fs.rmSync(root, { recursive: true, force: true });
    }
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
    const root = mutant("never-pass.js", 'armSabotage("never-pass", asyncHost)', 'armSabotage("none")');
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

  /** Run a snippet with the built modules; `preload` arms it first. */
  const snippet = (body: string, preload: boolean): string => {
    const imports = `
      const { armSabotage } = await import(${JSON.stringify(moduleUrl(PACKAGE, "sabotage.js"))});
      const api = await import(${JSON.stringify(moduleUrl(PACKAGE, "index.js"))});
      const { asyncHost } = await import(${JSON.stringify(moduleUrl(PACKAGE, "sabotage.host.js"))});
      const attempt = (action) => { try { action(); return "accepted"; } catch { return "refused"; } };
    `;
    const armed = preload ? ["--import", moduleUrl(PACKAGE, "never-pass.js")] : [];
    return String(node([...armed, "--input-type=module", "-e", imports + body]).stdout).trim();
  };

  it("after the preload, the mode cannot be changed", () => {
    const body = `console.log(attempt(() => armSabotage("none")), attempt(() => api.expect(1).toBe(1)));`;
    // "refused refused": the re-arm was rejected AND assertions still fail.
    expect(snippet(body, true)).toBe("refused refused");
  });

  it("the mode can be armed only once, and not after it has been used", () => {
    const twice = `console.log(attempt(() => armSabotage("none")), attempt(() => armSabotage("never-pass", asyncHost)));`;
    expect(snippet(twice, false)).toBe("accepted refused");
    const afterAssert = `api.expect(1).toBe(1); console.log(attempt(() => armSabotage("never-pass", asyncHost)));`;
    expect(snippet(afterAssert, false)).toBe("refused");
    const afterTest = `api.it("t", () => {}); console.log(attempt(() => armSabotage("never-pass", asyncHost)));`;
    expect(snippet(afterTest, false).split("\n")).toContain("refused");
    const unknown = `console.log(attempt(() => armSabotage("never_pass")), attempt(() => armSabotage("never-pass", asyncHost)));`;
    expect(snippet(unknown, false)).toBe("refused accepted");
  });

  it("never-pass without its async host is refused and leaves the mode open", () => {
    const body = `console.log(attempt(() => armSabotage("never-pass")), attempt(() => armSabotage("never-pass", asyncHost)));`;
    expect(snippet(body, false)).toBe("refused accepted");
  });

  it("the async host subpath is closed like the switch itself", async () => {
    const hidden = "@coding-adventures/test-bootstrap/sabotage.host";
    await expect(import(hidden)).rejects.toThrow("is not defined by");
  });

  it("Level 0 Ctx checks pass normally and fail under never-pass", () => {
    const body = `
      const ctx = new api.Ctx(0n, false);
      const one = { kind: "int", text: "1" };
      console.log(ctx.deepEqual(one, one).status, ctx.errorIs("x", "x").status);
    `;
    expect(snippet(body, false)).toBe("pass pass");
    expect(snippet(body, true)).toBe("fail fail");
  });

  it("CLI: --sabotage never-pass applies to test files, other modes are refused", () => {
    const cli = path.join(PACKAGE, "bin", "cli.mjs");
    const file = path.join(PACKAGE, "tests", "fixtures", "never-pass", "suite.ts");
    expect(run([cli, file]).status).toBe(0);
    const outcome = run([cli, "--sabotage", "never-pass", file]);
    expect(outcome.status).toBe(1);
    expect(outcome.unasserted.length).toBe(UNASSERTED.length);
    for (const mode of ["always-pass", "invert", "timeout", "crash"]) {
      const refused = run([cli, "--sabotage", mode, file]);
      expect(refused.status).toBe(2);
      expect(refused.results.size).toBe(0);
      expect(refused.stderr).toContain("does not apply to test files");
    }
  });
});
