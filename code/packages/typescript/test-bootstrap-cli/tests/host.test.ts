/** The adapters and the composition (src/cli.host.ts), with fake Node functions. */
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  bindReporter,
  bindTapOut,
  bindTestRunner,
  bindTextReader,
  corpusGrant,
  cutLine,
  main,
  MAX_LINE_BYTES,
  MAX_OUTPUT_BYTES,
  nodeHost,
  plainPath,
  runEntry,
  testEnvironment,
  testGrant,
} from "../dist/cli.host.js";
import type { Runner } from "../dist/cli.host.js";
import { plan } from "../dist/cli.js";
import { readVerdict, verdictLines } from "../dist/verdict.js";
import type { RunnerEvent } from "../dist/verdict.js";
import { bytes, errno, fakeHost, fakeReadFs, fakeSpawn, ran, verdictOf } from "./fakes.ts";

const lines = () => {
  const out: string[] = [];
  return { out, sink: { write: (text: string) => out.push(text) } };
};
const broken = {
  write: (): never => {
    throw new Error("closed");
  },
};

describe("TapOut adapter", () => {
  it("writes typed records as escaped lines", () => {
    const { out, sink } = lines();
    bindTapOut(sink).ok(1, "a\nok 2 - forged");
    assert.deepEqual(out, ["ok 1 - a\\u000aok 2 - forged\n"]);
    assert.throws(() => bindTapOut(broken).plan(1), { code: "WRITE_FAILED" });
  });
});

describe("Reporter adapter", () => {
  it("writes one prefixed, escaped line per call (CWE-117)", () => {
    const info = lines();
    const problem = lines();
    const report = bindReporter(info.sink, problem.sink);
    report.info("ok 1\n::error::x");
    report.problem("##[error]");
    assert.deepEqual(info.out, ["info: ok 1\\u000a::error::x\n"]);
    assert.deepEqual(problem.out, ["problem: #\\u0023[error]\n"]);
  });

  it("cuts a long line at a code point boundary (CWE-400)", () => {
    const cut = cutLine("é".repeat(MAX_LINE_BYTES));
    assert.ok(Buffer.byteLength(cut) <= MAX_LINE_BYTES);
    assert.ok(cut.endsWith("é [truncated]"));
    assert.equal(cutLine("short"), "short");
  });

  it("drops lines past the budget, saying so once, for each stream alone", () => {
    const info = lines();
    const problem = lines();
    const report = bindReporter(info.sink, problem.sink, 2);
    for (const line of ["a", "b", "c", "d"]) report.info(line);
    report.problem("still heard");
    assert.deepEqual(info.out, ["info: a\n", "info: b\n", "info: [more lines dropped]\n"]);
    assert.deepEqual(problem.out, ["problem: still heard\n"]);
  });

  it("narrows to fewer lines that count against the parent", () => {
    const info = lines();
    const problem = lines();
    const report = bindReporter(info.sink, problem.sink, 2);
    const child = report.limited(1);
    child.info("a");
    child.info("b");
    child.problem("p");
    report.info("c");
    report.info("d");
    assert.deepEqual(info.out, ["info: a\n", "info: [more lines dropped]\n", "info: c\n", "info: [more lines dropped]\n"]);
    assert.deepEqual(problem.out, ["problem: p\n"]);
    for (const budget of [-1, 1.5, 2]) assert.throws(() => report.limited(budget), { code: "INVALID_LIMIT" });
    assert.throws(() => bindReporter(broken, broken).info("x"), { code: "WRITE_FAILED" });
  });
});

describe("TextReader adapter", () => {
  const fs = () =>
    fakeReadFs({
      "/a": { content: bytes("\ufeffalpha") },
      "/link": { link: true },
      "/loop": { openError: "ELOOP" },
      "/dir": { directory: true },
      "/denied": { openError: "EACCES" },
      "/notdir": { lstatError: "ENOTDIR" },
      "/bad": { content: new Uint8Array([0xff]) },
      "/big": { content: new Uint8Array(11) },
    });
  const granted = (path: string) => new Map([["k", path]]);

  it("reads the granted file as it is and closes it", async () => {
    const files = fs();
    assert.equal(await bindTextReader(granted("/a"), files).read("k"), "\ufeffalpha");
    assert.equal(files.open.size, 0);
  });

  it("refuses what was not granted: there is no path to traverse (CWE-22)", async () => {
    const reader = bindTextReader(granted("/a"), fs());
    for (const key of ["/a", "../a", "other"]) await assert.rejects(reader.read(key), { code: "NOT_GRANTED" });
  });

  it("answers each failure with its code, never a path (CWE-59, CWE-209)", async () => {
    const cases: [string, string][] = [
      ["/missing", "NOT_FOUND"],
      ["/notdir", "NOT_FOUND"],
      ["/link", "NOT_REGULAR_FILE"],
      ["/loop", "NOT_REGULAR_FILE"],
      ["/dir", "NOT_REGULAR_FILE"],
      ["/denied", "READ_FAILED"],
      ["/bad", "NOT_UTF8"],
    ];
    for (const [path, code] of cases) {
      const files = fs();
      await assert.rejects(bindTextReader(granted(path), files).read("k"), { code, message: code });
      assert.equal(files.open.size, 0, path);
    }
  });

  it("bounds one file and the total, shared with narrowed readers (CWE-400)", async () => {
    await assert.rejects(bindTextReader(granted("/big"), fs(), { file: 10, total: 100 }).read("k"), {
      code: "TOO_LARGE",
    });
    const reader = bindTextReader(new Map([["z", "/a"], ["a", "/a"]]), fs(), { file: 10, total: 12 });
    assert.deepEqual(reader.names(), ["a", "z"]);
    const narrowed = reader.narrow(["a"]);
    assert.deepEqual(narrowed.names(), ["a"]);
    await narrowed.read("a");
    await assert.rejects(narrowed.read("z"), { code: "NOT_GRANTED" });
    await assert.rejects(reader.read("z"), { code: "TOO_LARGE" });
    assert.throws(() => narrowed.narrow(["z"]), { code: "NOT_GRANTED" });
  });
});

describe("TestRunner adapter", () => {
  const runner = (changes: Partial<Runner> = {}) => {
    const spawned = fakeSpawn(ran({ stderr: verdictOf("/work/a.ts", "/work/b.ts") }));
    const echoed: string[] = [];
    const bound: Runner = {
      program: "/opt/node",
      cwd: "/work",
      platform: "linux",
      neverPass: "file:///lib/never-pass.js",
      reporter: "file:///lib/reporter.mjs",
      env: {},
      spawn: spawned.spawn,
      isFile: () => true,
      stdout: (chunk) => echoed.push(`out:${new TextDecoder().decode(chunk)}`),
      stderr: (chunk) => echoed.push(`err:${new TextDecoder().decode(chunk)}`),
      ...changes,
    };
    return { bound, spawned, echoed };
  };
  const granted = new Map([["a", "/work/a.ts"], ["b", "/work/b.ts"]]);

  it("starts one fixed program with the granted files and the given environment", async () => {
    const { bound, spawned } = runner();
    const result = await bindTestRunner(granted, bound).run(["a", "b"], 5n, "Off");
    assert.deepEqual(result, { status: 0, tap: new Uint8Array(), lcov: null });
    const [program, args, options] = spawned.calls[0]!;
    assert.equal(program, "/opt/node");
    assert.deepEqual(args, [
      "--experimental-strip-types",
      "--test",
      "--test-reporter=tap",
      "--test-reporter-destination=stdout",
      "--test-reporter=file:///lib/reporter.mjs",
      "--test-reporter-destination=stderr",
      "/work/a.ts",
      "/work/b.ts",
    ]);
    assert.deepEqual(options.env, {});
    assert.equal(options.maxBuffer, MAX_OUTPUT_BYTES);
    assert.ok(options.timeout > 0);
  });

  it("adds the never-pass preload, and only then", async () => {
    const { bound, spawned } = runner();
    await bindTestRunner(granted, bound).run(["a"], 0n, "NeverPass");
    assert.deepEqual(spawned.calls[0]![1], [
      "--experimental-strip-types",
      "--import",
      "file:///lib/never-pass.js",
      "--test",
      "--test-reporter=tap",
      "--test-reporter-destination=stdout",
      "--test-reporter=file:///lib/reporter.mjs",
      "--test-reporter-destination=stderr",
      "/work/a.ts",
    ]);
  });

  it("copies both streams and reports the runner's own status", async () => {
    const { bound, echoed } = runner({ spawn: fakeSpawn(ran({ status: 1, stdout: bytes("T"), stderr: bytes("E") })).spawn });
    assert.equal((await bindTestRunner(granted, bound).run(["a"], 0n, "Off")).status, 1);
    assert.deepEqual(echoed, ["out:T", "err:E"]);
  });

  it("accepts status 0 only when every file ran a test (CWE-754)", async () => {
    const cases: [Uint8Array | null, string][] = [
      [null, "RESULT_UNREADABLE"],
      [bytes('tf-verdict {"file":"/work/a.ts","completed":1}\n'), "RESULT_UNREADABLE"],
      [verdictOf(), "NOT_RUN"],
      [verdictOf("/work/a.ts"), "NOT_RUN"],
      [bytes('tf-verdict {"file":"/work/a.ts","completed":0}\ntf-verdict {"end":true}\n'), "NOT_RUN"],
    ];
    for (const [stderr, code] of cases) {
      const { bound } = runner({ spawn: fakeSpawn(ran({ stderr })).spawn });
      await assert.rejects(bindTestRunner(granted, bound).run(["a", "b"], 0n, "Off"), { code });
    }
  });

  it("keeps its records out of the standard error it copies", async () => {
    const stderr = Buffer.concat([bytes("warn\n"), verdictOf("/work/a.ts"), new Uint8Array([0xff])]);
    const copied: Uint8Array[] = [];
    const { bound } = runner({ spawn: fakeSpawn(ran({ stderr })).spawn, stderr: (chunk) => copied.push(chunk) });
    await bindTestRunner(granted, bound).run(["a"], 0n, "Off");
    assert.deepEqual([...Buffer.concat(copied)], [...bytes("warn\n"), 0xff]);
  });

  it("never turns a run that did not finish into success (CWE-754)", async () => {
    const cases: [Parameters<typeof ran>[0], string][] = [
      [{ status: null, error: errno("ETIMEDOUT") }, "TIMED_OUT"],
      [{ status: null, error: errno("ENOBUFS") }, "OUTPUT_LIMIT_EXCEEDED"],
      [{ status: null, error: errno("ENOENT") }, "START_FAILED"],
      [{ status: null, signal: "SIGKILL" }, "KILLED"],
      [{ status: 0, signal: "SIGTERM" }, "KILLED"],
      [{ status: null }, "KILLED"],
    ];
    for (const [result, code] of cases) {
      const { bound } = runner({ spawn: fakeSpawn(ran(result)).spawn });
      await assert.rejects(bindTestRunner(granted, bound).run(["a"], 0n, "Off"), { code });
    }
  });

  it("refuses before starting anything", async () => {
    const { bound, spawned } = runner();
    const port = bindTestRunner(granted, bound);
    await assert.rejects(port.run([], 0n, "Off"), { code: "NO_FILES" });
    await assert.rejects(port.run(["c"], 0n, "Off"), { code: "NOT_GRANTED" });
    await assert.rejects(port.run(["/work/a.ts"], 0n, "Off"), { code: "NOT_GRANTED" });
    // Patterns, and names that are not test files (the manifest grants only these).
    for (const path of ["/w/*.ts", "/w/a?.ts", "/w/[ab].ts", "/w/{a,b}.ts", "/etc/passwd", "/w/a.tsx"]) {
      const pattern = bindTestRunner(new Map([["a", path]]), bound);
      await assert.rejects(pattern.run(["a"], 0n, "Off"), { code: "NOT_GRANTED" });
    }
    const absent = bindTestRunner(granted, runner({ isFile: (path) => path.endsWith("a.ts") }).bound);
    await assert.rejects(absent.run(["a", "b"], 0n, "Off"), { code: "NOT_FOUND" });
    assert.equal(spawned.calls.length, 0);
  });

  // `node --test` 22.23.5 reads each of these as a glob: the reviewer saw it
  // run nothing and exit 0, skip the file beside a good one, or run another.
  const GLOBS = ["/w/a@(b).js", "/w/c+(d).js", "/w/g\\h.js", "/w/x+(y)/bad.js", "/w/a!(b).js"];
  // What the check used to be.
  const OLD_PATTERN = /[*?[{]/;

  it("refuses every glob spelling before starting anything (CWE-754)", async () => {
    const { bound, spawned } = runner();
    const others = ["/w/a(b).js", "/w/a|b.js", "/w/a}.js", "/w/a].js", "/w/a\n.js", "/w/a\0.js", "/w/\u00e9.js", "C:/w/a.js"];
    for (const path of [...GLOBS, ...others]) {
      const port = bindTestRunner(new Map([["good", "/w/ok.js"], ["a", path]]), bound);
      await assert.rejects(port.run(["good", "a"], 0n, "Off"), { code: "NOT_GRANTED" }, JSON.stringify(path));
    }
    assert.equal(spawned.calls.length, 0);
  });

  it("the old deny-list let those cases through: the control for the test above (CWE-754)", () => {
    for (const path of GLOBS) assert.equal(OLD_PATTERN.test(path), false, path);
  });

  it("allows the listed characters, and Windows separators only on Windows (CWE-754)", () => {
    assert.equal(plainPath("/a b/Az09._-@+=,~/t.test.ts", "linux"), true);
    assert.equal(plainPath("C:\\work\\a~1\\t.ts", "win32"), true);
    assert.equal(plainPath("c:/work/t.ts", "win32"), true);
    assert.equal(plainPath("C:\\work\\t.ts", "linux"), false);
    assert.equal(plainPath("C:\\x+(y)\\t.ts", "win32"), false);
    assert.equal(plainPath("C:\\work\\D:\\t.ts", "win32"), false);
    assert.equal(plainPath("/a:b/t.ts", "linux"), false);
  });

  it("narrows to some of the files and cannot widen again", async () => {
    const { bound } = runner();
    const narrowed = bindTestRunner(granted, bound).narrow(["a"]);
    await narrowed.run(["a"], 0n, "Off");
    await assert.rejects(narrowed.run(["b"], 0n, "Off"), { code: "NOT_GRANTED" });
    assert.throws(() => narrowed.narrow(["b"]), { code: "NOT_GRANTED" });
  });
});

describe("the test files' environment", () => {
  const host = { HOME: "/home/someone", PATH: "/bin", SECRET_TOKEN: "s", SYSTEMROOT: "C:\\Windows", USERNAME: "someone" };

  it("is empty, whatever the caller's holds (CWE-526)", () => {
    assert.deepEqual(testEnvironment("linux", host), {});
    assert.deepEqual(testEnvironment("darwin", host), {});
    assert.deepEqual(testEnvironment("linux", { NODE_V8_COVERAGE: "/tmp/c" }), { NODE_V8_COVERAGE: "" });
  });

  it("on Windows gives every variable libuv would copy, with nothing of the user's", () => {
    const env = testEnvironment("win32", host);
    assert.equal(env["SYSTEMROOT"], "C:\\Windows");
    assert.equal(env["WINDIR"], "");
    for (const name of ["PATH", "USERNAME", "USERPROFILE", "TEMP", "HOMEPATH"]) assert.equal(env[name], "");
    assert.equal(env["HOME"], undefined);
    assert.equal(env["SECRET_TOKEN"], undefined);
  });
});

describe("grants", () => {
  it("grants exactly the named files, each as one absolute path", () => {
    assert.deepEqual([...testGrant(plan(["a.ts", "/x/b.ts"]), () => "/work")], [
      ["test/0", resolve("/work", "a.ts")],
      ["test/1", resolve("/x/b.ts")],
    ]);
    assert.equal(testGrant(plan([]), () => "/work").size, 0);
  });

  it("grants the corpus places in order of preference", () => {
    const here = "/repo/code/packages/typescript/test-bootstrap-cli/dist";
    const names = [...corpusGrant({ env: { TF_CORPUS: "c.tfv" }, here, cwd: () => "/work" })];
    assert.deepEqual(names.map(([name]) => name), [...names.map(([name]) => name)].sort());
    assert.equal(names[0]![1], resolve("/work/c.tfv"));
    const [first] = [...corpusGrant({ env: {}, here, cwd: () => "/work" }).values()];
    assert.equal(first, resolve("/repo/code/specs/fixtures/test-bootstrap-v1/cases.tfv"));
    assert.equal(names.length, 1, "a set TF_CORPUS is the only place (CWE-754)");
    assert.equal(corpusGrant({ env: {}, here, cwd: () => "/work" }).size, 3);
    assert.throws(() => corpusGrant({ env: { TF_CORPUS: "" }, here, cwd: () => "/work" }), /\.tfv/);
    assert.throws(() => corpusGrant({ env: { TF_CORPUS: "/etc/passwd" }, here, cwd: () => "/work" }), /\.tfv/);
  });
});

describe("main", () => {
  it("writes the document to standard output", async () => {
    const { host, out, err } = fakeHost({ args: ["--version"] });
    assert.equal(await main(host), 0);
    assert.equal(out(), "0.2.0\n");
    assert.equal(err(), "");
  });

  it("wires the runner: working directory, preload, empty environment, echo", async () => {
    const spawned = fakeSpawn(ran({ status: 1, stdout: bytes("TAP"), stderr: bytes("noise") }));
    const { host, out, err } = fakeHost({
      args: ["--sabotage", "never-pass", "a.ts"],
      env: { SECRET_TOKEN: "s" },
      spawn: spawned.spawn,
    });
    assert.equal(await main(host), 1);
    const [program, args, options] = spawned.calls[0]!;
    assert.equal(program, "/node");
    assert.deepEqual(args.slice(1, 4), ["--import", "file:///never-pass.js", "--test"]);
    assert.equal(options.cwd, "/work");
    assert.deepEqual(options.env, testEnvironment(host.platform, host.env));
    assert.equal(out(), "TAP");
    assert.equal(err(), "noise");
  });

  it("runs the self-corpus from TF_CORPUS", async () => {
    const corpus = fileURLToPath(new URL("../../../../specs/fixtures/test-bootstrap-v1/cases.tfv", import.meta.url));
    const readFs = fakeReadFs({ [resolve("/work", "c.tfv")]: { content: readFileSync(corpus) } });
    const { host, out } = fakeHost({ env: { TF_CORPUS: "c.tfv" }, readFs });
    assert.equal(await main(host), 0);
    assert.match(out(), /^TAP version 14\n# tf-lane: typescript\n# tf-seed: 0\n1\.\.85\n/);
  });

  it("fails on a missing TF_CORPUS although the checkout copy exists (CWE-754)", async () => {
    const here = "/repo/code/packages/typescript/test-bootstrap-cli/dist";
    const [checkout] = [...corpusGrant({ env: {}, here, cwd: () => "/work" }).values()];
    const readFs = fakeReadFs({ [checkout!]: { content: bytes("never read") } });
    const { host, out, err } = fakeHost({ env: { TF_CORPUS: "absent.tfv" }, readFs });
    assert.equal(await main(host), 1);
    assert.equal(out(), "");
    assert.match(err(), /could not be found/);
  });

  it("reports an unexpected error on one line and fails", async () => {
    const { host, err } = fakeHost({
      readFs: fakeReadFs({ [resolve("/work", "c.tfv")]: { content: bytes("junk") } }),
      env: { TF_CORPUS: "c.tfv" },
    });
    assert.equal(await main(host), 1);
    assert.match(err(), /^problem: unexpected fatal error: .*first line.*\n$/);
    const thrown = fakeHost({
      args: ["a.ts"],
      spawn: () => {
        throw "not an Error";
      },
    });
    assert.equal(await main(thrown.host), 1);
    assert.equal(thrown.err(), "problem: unexpected fatal error: not an Error\n");
  });

  it("takes the real process when given none", () => {
    const host = nodeHost();
    assert.equal(host.cwd(), process.cwd());
    assert.ok(host.neverPass().endsWith("/never-pass.js"));
    assert.ok(host.reporter().endsWith("/bin/verdict-reporter.mjs"));
    assert.equal(host.isFile(fileURLToPath(import.meta.url)), true);
    assert.equal(host.isFile("/no/such/file"), false);
    assert.equal(host.isFile(process.cwd()), false);
  });
});

describe("the verdict reporter", () => {
  const lines = async (events: RunnerEvent[]): Promise<string[]> => {
    async function* stream() {
      yield* events;
    }
    const out: string[] = [];
    for await (const line of verdictLines(stream())) out.push(line);
    return out;
  };

  it("records each file's passed and failed tests, then the end", async () => {
    const out = await lines([
      { type: "test:pass", data: { file: "/x" } },
      { type: "test:summary", data: { file: "/a", counts: { passed: 1, failed: 2 } } },
      { type: "test:summary", data: { counts: { passed: 9, failed: 0 } } },
      { type: "test:summary", data: { file: "/b" } },
      { type: "test:coverage" },
    ]);
    assert.deepEqual(out, ['tf-verdict {"file":"/a","completed":3}\n', 'tf-verdict {"end":true}\n']);
    assert.deepEqual(readVerdict(out), { complete: true, ran: new Set(["/a"]) });
  });

  it("believes nothing it cannot read", () => {
    const bad = ["tf-verdict {", "tf-verdict null", 'tf-verdict {"file":"/a","completed":"1"}', 'tf-verdict {"file":1,"completed":1}'];
    assert.deepEqual(readVerdict(bad), { complete: false, ran: new Set() });
  });
});

describe("the entry", () => {
  const target = () => {
    const listeners: (() => void)[] = [];
    const stream = { on: (_event: "error", listener: () => void) => listeners.push(listener) };
    return { listeners, process: { stdout: stream, stderr: stream, exitCode: undefined as number | undefined } };
  };

  it("sets the status of the run", async () => {
    const { listeners, process: fake } = target();
    await runEntry(fake, async () => 2);
    assert.equal(fake.exitCode, 2);
    assert.equal(listeners.length, 2);
  });

  it("fails when a write fails, during the run or after it", async () => {
    const during = target();
    await runEntry(during.process, async () => {
      during.listeners[0]!();
      return 0;
    });
    assert.equal(during.process.exitCode, 1);
    const after = target();
    await runEntry(after.process, async () => 0);
    after.listeners[1]!();
    assert.equal(after.process.exitCode, 1);
  });

  it("fails when the run itself rejects", async () => {
    const { process: fake } = target();
    await runEntry(fake, () => Promise.reject(new Error("report failed")));
    assert.equal(fake.exitCode, 1);
  });
});
