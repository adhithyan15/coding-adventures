/**
 * entry.test.ts -- a tool runs because of its command line, never because of
 * its environment.
 *
 * Every tool once asked `process.env.VITEST` whether to run `main`. With that
 * variable inherited from anywhere, `cp x backup && rm x` copied nothing,
 * reported success, and then removed the original (CWE-489). Each tool here
 * is started as a real process whose environment (an argument to the child, so
 * this process's own is never changed) says it is under test.
 */

import { afterAll, describe, expect, it } from "vitest";
import { spawnReal } from "./real-cli.js";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { entryProblems } from "./entry-check.js";

const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;
const at = (name: string) => fileURLToPath(new URL(`../${name}`, import.meta.url));

/** A tool is a source file with a CLI spec of the same name. */
const tools = fs
  .readdirSync(at("src"))
  .map((file) => file.replace(/\.ts$/, ""))
  .filter((name) => fs.existsSync(at(`${name}.json`)));

/** Where each child runs, and its `HOME`. */
const scratch = fs.mkdtempSync(path.join(os.tmpdir(), "entry-"));
afterAll(() => fs.rmSync(scratch, { recursive: true, force: true }));

/** The variables test runners and build systems are known to set. */
const UNDER_TEST = { VITEST: "1", NODE_ENV: "test" };

describe("CWE-489: the environment cannot switch a tool off", () => {
  it("finds the tools", () => {
    expect(tools).toEqual(expect.arrayContaining(["cp", "rm", "tar", "xargs", "yes"]));
  });

  /** Start `script` under tsx, as a user would, and ask for its help. */
  const help = (script: string) =>
    spawnReal(process.execPath, ["--import", TSX, script, "--help"], {
      cwd: scratch,
      env: UNDER_TEST,
      encoding: "utf-8",
      timeout: 30_000,
    });
  const answers = (tool: string) => ({ status: 0, stdout: expect.stringContaining(tool) });

  it.each(tools)("%s answers --help with VITEST=1", (tool) => {
    expect(help(at(`src/${tool}.ts`))).toMatchObject(answers(tool));
  }, 40_000);

  /**
   * Every tool decides whether to run. Written out, so that a tool cannot
   * drop off the list (and out of these tests) unnoticed.
   */
  const GUARDED = [
    "basename", "cat", "chmod", "chown", "cmp", "comm", "cp", "cut", "df",
    "diff", "dirname", "du", "echo", "env", "expand", "false", "fold",
    "grep", "groups", "head", "id", "join", "ln", "logname", "ls", "md5sum",
    "mkdir", "mv", "nl", "nproc", "paste", "printenv", "pwd", "realpath",
    "rev", "rm", "rmdir", "seq", "sha256sum", "sleep", "sort", "split",
    "tail", "tar", "tee", "touch", "tr", "true", "tty", "uname", "unexpand",
    "uniq", "wc", "whoami", "xargs", "yes",
  ];
  const source = (file: string) => fs.readFileSync(at(`src/${file}`), "utf-8");

  it("guards exactly these tools", () => {
    expect([...tools].sort()).toEqual(GUARDED);
  });

  it.each(GUARDED)("%s acts on load only through the guard", (tool) => {
    expect(entryProblems(source(`${tool}.ts`))).toEqual([]);
  });

  it("no source file mentions the test runner's variables", () => {
    for (const file of fs.readdirSync(at("src"))) {
      expect(source(file), file).not.toMatch(/VITEST|NODE_ENV/);
    }
  });

  // tsx runs `cp.ts` when asked for `cp.js`, which must not then be a no-op.
  it.each(GUARDED)("%s runs when started by its .js name", (tool) => {
    expect(help(at(`src/${tool}.js`))).toMatchObject(answers(tool));
  }, 40_000);

  // The same goes for `.jsx`. One tool shows the loader doing it; `isEntry`
  // treats them all alike.
  it("cp runs when started by its .jsx name", () => {
    expect(help(at("src/cp.jsx"))).toMatchObject(answers("cp"));
  }, 40_000);

  // The same file, loaded but not the program, is mute.
  it.each(GUARDED)("%s does nothing when only imported", (tool) => {
    const url = pathToFileURL(at(`src/${tool}.ts`)).href;
    const child = spawnReal(
      process.execPath,
      ["--import", TSX, "--input-type=module", "--eval", `await import(${JSON.stringify(url)})`, "--", "--help"],
      // Nothing of vitest's: an env-based guard would keep quiet here for
      // the wrong reason (see `real-cli.ts`).
      { cwd: scratch, encoding: "utf-8", timeout: 30_000 },
    );
    expect(child).toMatchObject({ status: 0, stdout: "", stderr: "" });
  }, 40_000);
});

/** The check must be able to fail, or passing it means nothing. */
describe("entryProblems", () => {
  const HEAD = 'import { runAsTool } from "./node-io.js";\nfunction run() {}\n';
  const GUARD = "runAsTool(import.meta.url, run);\n";

  it("accepts a tool in the expected shape", () => {
    expect(entryProblems(`${HEAD}const A = new Set([1]);\n${GUARD}`)).toEqual([]);
  });

  it.each([
    ["a guard over several lines", "if (\n  !process.env.CI\n) {\n  run();\n}\n"],
    ["a bare call", "run();\n"],
    ["a second call beside the guard", `run();\n${GUARD}`],
    ["no guard at all", ""],
    ["a conditional guard", `if (Math.random()) ${GUARD}`],
    ["other arguments", "runAsTool(import.meta.url, other);\n"],
    ["a call in an initialiser", `const done = run();\n${GUARD}`],
    ["a function invoked on load", `const x = (() => run())();\n${GUARD}`],
    ["a static block", `class A { static { run(); } }\n${GUARD}`],
    ["an import for effect", `import "./other.js";\n${GUARD}`],
    ["the environment under another name", `const e = globalThis.process;\n${GUARD}`],
    ["the environment from its module", `import p from "node:process";\n${GUARD}`],
    ["the environment inside run", `function f() { return process.env.X; }\n${GUARD}`],
    ["statements after the guard", `${GUARD}const later = 1;\n${GUARD}`],
    ["a stray brace after the guard", `${GUARD}}\n`],
    ["a syntax error inside a function", `function f() { const = ; }\n${GUARD}`],
    ["an unclosed guard", "runAsTool(import.meta.url, run;\n"],
    ["a computed method name", `class A { [run()](){} }\n${GUARD}`],
    ["a computed name in an object", `const o = { [run()](){} };\n${GUARD}`],
    ["a getter read", `const o = { get a() { return run(); } };\nconst v = o.a;\n${GUARD}`],
    ["a getter read by element", `const v = o["a"];\n${GUARD}`],
    ["a destructured getter", `const { a } = o;\n${GUARD}`],
    ["a spread", `const v = { ...o };\n${GUARD}`],
    ["a setter write", `const v = (o.a = 1);\n${GUARD}`],
    ["a decorator", `class A { @dec m() {} }\n${GUARD}`],
    ["a call in an extends clause", `class A extends run() {}\n${GUARD}`],
    ["the environment in an extends clause", `function f() { class A extends process.X {} }\n${GUARD}`],
    ["a function shadowing a helper", `function fileURLToPath() { run(); }\nconst a = fileURLToPath();\n${GUARD}`],
    ["a variable shadowing a helper", `const path = { resolve: run };\n${GUARD}`],
    ["a class shadowing a global", `class Set {}\n${GUARD}`],
    ["an alias taking a helper's name", `import { x as fileURLToPath } from "node:url";\n${GUARD}`],
    ["a helper from another module", `import path from "./other.js";\n${GUARD}`],
    ["a star re-export", `export * from "./other.js";\n${GUARD}`],
    ["a named re-export", `export { x } from "./other.js";\n${GUARD}`],
    // `\u0061` is `a`: the same name, spelled so that raw text does not match.
    ["an escaped name shadowing a helper", `const p\\u0061th = { resolve: run };\nconst v = path.resolve();\n${GUARD}`],
    ["an escaped function name shadowing a helper", `function fileURLToP\\u0061th() { run(); }\nconst a = fileURLToPath("x");\n${GUARD}`],
    ["a getter run by a helper", `const a = fileURLToPath({ get href() { run(); return ""; } });\n${GUARD}`],
    ["a getter run by a constructor", `const m = new Map([{ get "0"() { run(); return 1; } }]);\n${GUARD}`],
    ["a static getter", `class A { static get href() { run(); return ""; } }\nconst a = fileURLToPath(A);\n${GUARD}`],
    ["a setter", `const o = { set a(v) { run(); } };\n${GUARD}`],
    ["a method run by a helper", `const a = fileURLToPath({ href: "x", protocol: "file:", hostname: "", pathname: { toString() { run(); return ""; } } });\n${GUARD}`],
    ["an arrow as a method", `const a = fileURLToPath({ codePointAt: () => run() });\n${GUARD}`],
    ["a method in a helper's argument", `const m = new Set([{ next() { run(); } }]);\n${GUARD}`],
    ["a function lent to a conversion", `const o = { toString: run };\n${GUARD}`],
    ["a shorthand conversion", `const o = { valueOf };\n${GUARD}`],
    ["a quoted conversion", `const o = { "toString": run };\n${GUARD}`],
    ["a static conversion", `class A { static toString() { run(); return ""; } }\n${GUARD}`],
    ["a static conversion field", `class A { static valueOf = () => run(); }\n${GUARD}`],
    ["a disposer called on load", `using x = run;\n${GUARD}`],
    ["an async disposer called on load", `await using x = run;\n${GUARD}`],
    // The guard's arguments are syntax, not names: a string is not one.
    ["a string in place of import.meta.url", 'runAsTool("import.meta.url", run);\n'],
    ["a string in place of run", 'runAsTool(import.meta.url, "run");\n'],
    ["a string posing as import.meta", 'runAsTool("import.meta".url, run);\n'],
    ["a member of a string posing as import.meta", `const a = "import.meta".url;\n${GUARD}`],
    // A wrapper around a function does not stop a helper calling it.
    ["a parenthesised arrow as a method", `const m = new Set([{ next: (() => run()) }]);\n${GUARD}`],
    ["a cast arrow as a method", `const a = fileURLToPath({ codePointAt: (() => run()) as never });\n${GUARD}`],
    ["a conditional arrow as a method", `const m = new Set([{ next: flag ? () => run() : 0 }]);\n${GUARD}`],
    ["a satisfies arrow as a method", `const m = new Set([{ next: (() => run()) satisfies unknown }]);\n${GUARD}`],
    ["a wrapped function expression as a method", `const m = new Set([{ next: (function () { run(); }) }]);\n${GUARD}`],
  ])("rejects %s", (_, body) => {
    expect(entryProblems(HEAD + body)).not.toEqual([]);
  });

  // An escape changes how a name is spelled, not which name it is.
  it("reads an allowed helper's name however it is spelled", () => {
    const body = `import * as path from "node:path";\nconst a = p\\u0061th.join("a");\n`;
    expect(entryProblems(HEAD + body + GUARD)).toEqual([]);
  });

  it("accepts plain data, and methods no helper is handed", () => {
    const body = `const o = Object.freeze({ a: [1] });\nconst p = { m() {} };\nclass A { m() {} }\n`;
    expect(entryProblems(HEAD + body + GUARD)).toEqual([]);
  });

  it("rejects a guard that is not the one from node-io", () => {
    expect(entryProblems(`function runAsTool() {}\nfunction run() {}\n${GUARD}`)).not.toEqual([]);
  });
});
