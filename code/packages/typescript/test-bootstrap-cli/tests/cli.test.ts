/** The core (src/cli.ts) against fake ports.  No host access is exercised. */
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { execute, MAX_TEST_FILES, plan, testKey, USAGE_EXIT } from "../dist/cli.js";
import { PortError } from "../dist/host-ports.js";
import { fakePorts } from "./fakes.ts";

// One well-formed case that states a wrong hash, so the suite must fail it.
const GOOD = `tfv 1\nr R3 Kop S666e7631613634 Kinput X Khash I0\n`;
const usageOf = (args: string[]): string => {
  const chosen = plan(args);
  assert.equal(chosen.kind, "usage", JSON.stringify(chosen));
  return (chosen as { problems: string[] }).problems.join("\n");
};

describe("plan", () => {
  it("answers help and version with a document", () => {
    for (const args of [["--help"], ["-h"]]) {
      const chosen = plan(args) as { kind: string; text: string };
      assert.equal(chosen.kind, "document");
      assert.match(chosen.text, /test-bootstrap \[OPTIONS\] \[FILES\.\.\.\]/);
    }
    assert.deepEqual(plan(["--version"]), { kind: "document", text: "0.2.0\n" });
  });

  it("refuses help or version beside anything else, which would run nothing (CWE-754)", () => {
    for (const args of [["x.ts", "--help"], ["--version", "x.ts"], ["-bh", "x.ts"], ["--filter", "x.ts", "--help"]]) {
      assert.match(usageOf(args), /must be the only argument/, args.join(" "));
    }
  });

  it("refuses --filter, which would swallow a test file (CWE-754)", () => {
    for (const args of [["--filter", "a.ts"], ["-f", "a.ts"], ["--filter=x", "a.ts"], ["--filter", "x", "--self-corpus"]]) {
      assert.equal(usageOf(args), "usage error: --filter is not supported", args.join(" "));
    }
    // An empty value is refused too, by CLI Builder or here.
    assert.equal(plan(["--filter", "", "a.ts"]).kind, "usage");
  });

  it("refuses -- with no file after it, not a corpus run in its place (CWE-754)", () => {
    for (const args of [["--"], ["--seed", "1", "--"], ["--self-corpus", "--"], ["--sabotage", "never-pass", "--"]]) {
      assert.deepEqual(plan(args), { kind: "usage", problems: ["usage error: -- needs at least one test file"] });
    }
    // The control: without `--`, no file still means the self-corpus.
    assert.equal(plan([]).kind, "self-corpus");
    assert.equal(plan(["--", "a.ts"]).kind, "files");
  });

  it("runs the self-corpus when no file is named or it is forced", () => {
    assert.deepEqual(plan([]), { kind: "self-corpus", seed: 0n, alwaysPass: false });
    assert.deepEqual(plan(["--self-corpus", "--seed", "7"]), { kind: "self-corpus", seed: 7n, alwaysPass: false });
    // Files that would not run make it a usage error (CWE-754).
    assert.equal(plan(["--self-corpus", "a.ts"]).kind, "usage");
    assert.deepEqual(plan(["--sabotage", "always-pass"]), { kind: "self-corpus", seed: 0n, alwaysPass: true });
  });

  it("runs the named files, sabotaged only by never-pass", () => {
    assert.deepEqual(plan(["a.ts", "-s", "3", "b.ts"]), {
      kind: "files",
      files: ["a.ts", "b.ts"],
      seed: 3n,
      sabotage: "Off",
    });
    assert.equal((plan(["a.ts", "--sabotage", "never-pass"]) as { sabotage: string }).sabotage, "NeverPass");
    // After `--`, a name that looks like a flag is a file.
    assert.deepEqual((plan(["--", "--bail"]) as { files: string[] }).files, ["--bail"]);
  });

  it("refuses a sabotage mode that would not be applied (CWE-754)", () => {
    for (const mode of ["always-pass", "invert", "timeout", "crash"]) {
      assert.match(usageOf(["a.ts", "--sabotage", mode]), /does not apply to test files/);
    }
    for (const mode of ["never-pass", "invert", "timeout", "crash"]) {
      assert.match(usageOf(["--sabotage", mode]), /accepts only --sabotage always-pass/);
    }
  });

  it("refuses bad command lines (CWE-20)", () => {
    assert.match(usageOf(["--nope"]), /usage error \[unknown_flag\]/);
    assert.match(usageOf(["--sabotage", "bogus"]), /usage error \[invalid_enum_value\]/);
    assert.match(usageOf(["--seed", "x"]), /Invalid integer for "seed"/);
    assert.match(usageOf(["--seed=-1"]), /--seed needs a whole number/);
    assert.match(usageOf([""]), /must be a non-empty string/);
    assert.match(usageOf(Array(MAX_TEST_FILES + 1).fill("a.ts")), /more than 1024 test files/);
  });
});

describe("execute", () => {
  it("writes usage problems and ends with 2", async () => {
    const { ports, seen } = fakePorts();
    assert.deepEqual(await execute(plan(["--nope"]), ports), { status: USAGE_EXIT });
    assert.equal(seen.problem.length, 1);
    assert.equal(seen.runs.length, 0);
  });

  it("returns a document and touches no port", async () => {
    const { ports, seen } = fakePorts();
    assert.deepEqual(await execute(plan(["--version"]), ports), { status: 0, document: "0.2.0\n" });
    assert.deepEqual(seen, { info: [], problem: [], tap: [], runs: [] });
  });

  it("asks for the granted keys and passes the status through", async () => {
    for (const status of [0, 1, 7]) {
      const { ports, seen } = fakePorts({ run: () => status });
      assert.deepEqual(await execute(plan(["a.ts", "b.ts"]), ports), { status });
      assert.deepEqual(seen.runs, [[[testKey(0), testKey(1)], 0n, "Off"]]);
    }
  });

  it("turns every runner error into a failure with a message; a refused path is usage", async () => {
    const expected: [string, string[], RegExp][] = [
      ["NOT_FOUND", ["a.ts"], /^test file not found: a\.ts$/],
      ["NOT_FOUND", ["a.ts", "b.ts"], /^test file not found among: a\.ts, b\.ts$/],
      ["NOT_GRANTED", ["a[.ts"], /may hold only/],
      ["TIMED_OUT", ["a.ts"], /took too long/],
      ["OUTPUT_LIMIT_EXCEEDED", ["a.ts"], /wrote too much/],
      ["KILLED", ["a.ts"], /failed: KILLED/],
      ["NOT_RUN", ["a.ts"], /^no test ran to completion .* in: a\.ts$/],
      ["START_FAILED", ["a.ts"], /failed: START_FAILED/],
    ];
    for (const [code, files, message] of expected) {
      const { ports, seen } = fakePorts({
        run: () => {
          throw new PortError(code);
        },
      });
      assert.deepEqual(await execute(plan(files), ports), { status: code === "NOT_GRANTED" ? 2 : 1 });
      assert.match(seen.problem[0]!, message);
    }
  });

  it("does not swallow an error that is not the runner's", async () => {
    const { ports } = fakePorts({
      run: () => {
        throw new TypeError("a bug");
      },
    });
    await assert.rejects(execute(plan(["a.ts"]), ports), TypeError);
  });

  it("runs the first corpus that exists through the TAP port", async () => {
    const { ports, seen } = fakePorts({ corpus: { "c/1": ["NOT_FOUND"], "c/2": GOOD, "c/3": "not a corpus" } });
    const outcome = await execute(plan([]), ports);
    assert.equal(seen.tap[0], "header typescript");
    assert.equal(seen.tap[1], "plan 1");
    assert.equal(outcome.status, 1);
    assert.equal(seen.tap[2], "not ok 1 r");
  });

  it("fails when there is no corpus, or it holds no case", async () => {
    const none = fakePorts();
    assert.deepEqual(await execute(plan([]), none.ports), { status: 1 });
    assert.match(none.seen.problem[0]!, /could not be found/);
    const empty = fakePorts({ corpus: { "c/1": "tfv 1\n" } });
    assert.deepEqual(await execute(plan([]), empty.ports), { status: 1 });
    assert.match(empty.seen.problem[0]!, /holds no cases/);
    assert.equal(empty.seen.tap.length, 0);
  });

  it("does not fall through a corpus it may not read", async () => {
    const { ports } = fakePorts({ corpus: { "c/1": ["NOT_REGULAR_FILE"], "c/2": GOOD } });
    await assert.rejects(execute(plan([]), ports), { code: "NOT_REGULAR_FILE" });
  });
});
