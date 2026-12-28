/**
 * The real command against real files: the negative controls that fakes cannot
 * give, and two rules about the package itself.
 */
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const PACKAGE = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const fixture = (name: string): string => join("tests", "fixtures", name);
const PARITY = resolve(PACKAGE, "../test-bootstrap/tests/fixtures/never-pass/suite.ts");

const cli = (args: string[], env: Record<string, string> = {}) =>
  spawnSync(process.execPath, [join(PACKAGE, "bin", "cli.mjs"), ...args], {
    cwd: PACKAGE,
    encoding: "utf-8",
    env: { ...process.env, ...env },
  });

describe("negative controls", () => {
  it("a passing file exits 0", () => {
    const result = cli([fixture("passing.ts")]);
    assert.equal(result.status, 0, result.stdout + result.stderr);
  });

  it("a failing file fails the command", () => {
    const result = cli([fixture("failing.ts")]);
    assert.equal(result.status, 1);
    assert.match(result.stdout, /not ok .*adds wrongly/);
  });

  it("a describe body that throws fails the run (#22723)", () => {
    const result = cli([fixture("describe-throws.ts")]);
    assert.equal(result.status, 1);
    assert.match(result.stdout, /describe body threw/);
  });

  it("never-pass makes a passing file fail", () => {
    const result = cli(["--sabotage", "never-pass", fixture("passing.ts")]);
    assert.equal(result.status, 1);
    assert.match(result.stdout, /tf-never-pass: asserted/);
    const parity = cli(["--sabotage", "never-pass", PARITY]);
    assert.equal(parity.status, 1);
    assert.match(parity.stdout, /tf-never-pass: no-assertion/);
  });

  it("the self-corpus passes and its sabotage is caught", () => {
    assert.equal(cli([]).status, 0);
    const sabotaged = cli(["--sabotage", "always-pass"]);
    assert.equal(sabotaged.status, 1);
    assert.match(sabotaged.stdout, /^not ok /m);
  });

  it("a missing file fails, and a usage error exits 2", () => {
    const missing = cli([fixture("absent.ts")]);
    assert.equal(missing.status, 1);
    assert.match(missing.stderr, /^problem: test file not found: tests[\\/]fixtures[\\/]absent\.ts$/m);
    assert.equal(cli(["--nope"]).status, 2);
  });

  it("a passing file beside a glob-shaped one is refused, not half run (CWE-754)", () => {
    // Made here, under dist/, so that every parent directory is the checkout's.
    const scratch = mkdtempSync(join(PACKAGE, "dist", "glob-"));
    try {
      const failing = 'import { test } from "node:test";\ntest("must run", () => { throw new Error("ran"); });\n';
      mkdirSync(join(scratch, "x+(y)"));
      const names = ["a@(b).js", "c+(d).js", join("x+(y)", "bad.js"), "ab.js"];
      // A backslash is part of a name only on POSIX.
      if (process.platform !== "win32") names.push("g\\h.js");
      for (const name of names) writeFileSync(join(scratch, name), failing);
      for (const name of names.filter((each) => each !== "ab.js")) {
        for (const files of [[join(scratch, name)], [fixture("passing.ts"), join(scratch, name)]]) {
          const result = cli(["--", ...files]);
          assert.equal(result.status, 2, `${name}: ${result.stdout}${result.stderr}`);
          assert.equal(result.stdout, "", name);
          assert.match(result.stderr, /^problem: usage error: test file refused/);
          assert.ok(!result.stderr.includes(scratch) && !result.stderr.includes("bad.js"), "no path is echoed");
        }
      }
    } finally {
      rmSync(scratch, { recursive: true, force: true });
    }
  });

  it("after --, a flag's name is a file and cannot short-circuit the run (CWE-88)", () => {
    for (const name of ["--version", "--help"]) {
      const result = cli(["--", fixture("failing.ts"), name]);
      assert.equal(result.status, 2, result.stdout + result.stderr);
      assert.match(result.stderr, /test file refused/);
      assert.equal(result.stdout, "");
    }
  });

  it("-- with no file exits 2 and runs nothing (CWE-754)", () => {
    const result = cli(["--"]);
    assert.equal(result.status, 2, result.stdout + result.stderr);
    assert.equal(result.stdout, "");
    // The control: the same command line without `--` runs the corpus.
    assert.match(cli([]).stdout, /^TAP version 14/);
  });

  it("--self-corpus with a test file is a usage error (CWE-754)", () => {
    assert.equal(cli(["--self-corpus", fixture("failing.ts")]).status, 2);
  });

  it("a file that completes no test fails, sabotaged or not (CWE-754)", () => {
    const scratch = mkdtempSync(join(PACKAGE, "dist", "norun-"));
    const head = 'import { describe, it, test } from "node:test";\n';
    const cases: Record<string, string> = {
      empty: "",
      "top-exit": "process.exit(0);\n",
      "top-really-exit": "process.reallyExit(0);\n",
      "test-exit": `${head}test("a", () => {});\ntest("b", () => process.exit(0));\ntest("c", () => { throw 1; });\n`,
      "test-really-exit": `${head}test("a", () => process.reallyExit(0));\n`,
      "skip-todo": `${head}test.skip("a");\ntest.todo("b");\n`,
      "empty-suite": `${head}describe("s", () => {});\n`,
    };
    try {
      for (const [name, source] of Object.entries(cases)) {
        const file = join(scratch, `${name}.mjs`);
        writeFileSync(file, source);
        for (const flags of [[], ["--sabotage", "never-pass"]]) {
          // Alone, and beside a file that does run: each file answers for itself.
          for (const files of [[file], [fixture("passing.ts"), file]]) {
            const result = cli([...flags, "--", ...files]);
            assert.equal(result.status, 1, `${name} ${flags.join(" ")}: ${result.stdout}${result.stderr}`);
            assert.ok(!result.stderr.includes("tf-verdict"), name);
          }
        }
        assert.match(cli(["--", file]).stderr, /^problem: no test ran to completion/m, name);
      }
      // The control: one completed test beside a skipped one is enough.
      const mixed = join(scratch, "mixed.mjs");
      writeFileSync(mixed, `${head}test("a", () => {});\ntest.skip("b");\n`);
      const result = cli(["--", mixed, mixed]);
      assert.equal(result.status, 0, result.stdout + result.stderr);
    } finally {
      rmSync(scratch, { recursive: true, force: true });
    }
  });

  it("--filter, --help and --version cannot hide a failing file (CWE-754)", () => {
    const file = fixture("failing.ts");
    for (const args of [["--filter", file], ["-f", file], [file, "--help"], [file, "--version"], ["-bh", file]]) {
      assert.equal(cli(args).status, 2, args.join(" "));
    }
  });

  it("a closed output pipe exits 1 without a stack trace", async () => {
    const child = spawn(process.execPath, [join(PACKAGE, "bin", "cli.mjs")], { cwd: PACKAGE });
    child.stdout.destroy();
    let stderr = "";
    child.stderr.on("data", (chunk) => (stderr += chunk));
    const status = await new Promise((done) => child.on("close", done));
    assert.equal(status, 1);
    assert.doesNotMatch(stderr, /^\s+at /m);
  });

  it("a full disk exits 1 without a stack trace", { skip: !existsSync("/dev/full") }, () => {
    const full = openSync("/dev/full", "w");
    try {
      for (const args of [["--version"], ["--help"], [fixture("passing.ts")]]) {
        const result = spawnSync(process.execPath, [join(PACKAGE, "bin", "cli.mjs"), ...args], {
          cwd: PACKAGE,
          encoding: "utf-8",
          stdio: ["ignore", full, "pipe"],
        });
        assert.equal(result.status, 1, args.join(" "));
        assert.doesNotMatch(result.stderr, /^\s+at /m);
      }
    } finally {
      closeSync(full);
    }
  });

  it("a test sees none of the caller's environment", () => {
    const result = cli([fixture("environment.ts")], { TF_CLI_MARKER: "leak", PATH: process.env["PATH"] ?? "" });
    assert.equal(result.status, 0, result.stdout + result.stderr);
  });
});

/** The names of every package reachable from `directory`'s manifest. */
function closure(directory: string, all: boolean, seen = new Map<string, string>()): Map<string, string> {
  const manifest = JSON.parse(readFileSync(join(directory, "package.json"), "utf-8"));
  const wanted: Record<string, string> = { ...manifest.dependencies, ...(all ? manifest.devDependencies : {}) };
  for (const [name, range] of Object.entries(wanted)) {
    if (seen.has(name)) continue;
    seen.set(name, range);
    if (range.startsWith("file:")) closure(resolve(directory, range.slice("file:".length)), false, seen);
  }
  return seen;
}

describe("package rules", () => {
  it("depends on no contracts package, not even for types (P27)", () => {
    const names = [...closure(PACKAGE, true).keys()];
    assert.ok(names.includes("@coding-adventures/state-machine"), "the walk reaches the whole closure");
    assert.deepEqual(names.filter((name) => name.endsWith("-contracts")), []);
    assert.equal(closure(resolve(PACKAGE, "../test-bootstrap"), false).size, 0);
  });

  it("only the host file in src/ touches the host (CLAUDE.md rule 17)", () => {
    const touches = /from\s+"(node:)?(fs|path|process|child_process|url|os)"|\bconsole\.|\bprocess\./;
    const found = readdirSync(join(PACKAGE, "src")).filter((name) =>
      touches.test(readFileSync(join(PACKAGE, "src", name), "utf-8")),
    );
    assert.deepEqual(found, ["cli.host.ts"]);
  });
});
