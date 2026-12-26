/**
 * entry.test.ts -- a tool runs because of its command line, never because of
 * its environment.
 *
 * Every tool once asked `process.env.VITEST` whether to run `main`. With that
 * variable inherited from anywhere, `cp x backup && rm x` copied nothing,
 * reported success, and then removed the original (CWE-489). Each tool here
 * is started as a real process whose environment (an argument to `spawn`, so
 * this process's own is never changed) says it is under test.
 */

import { describe, expect, it } from "vitest";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath, pathToFileURL } from "node:url";

const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;
const at = (name: string) => fileURLToPath(new URL(`../${name}`, import.meta.url));

/** A tool is a source file with a CLI spec of the same name. */
const tools = fs
  .readdirSync(at("src"))
  .map((file) => file.replace(/\.ts$/, ""))
  .filter((name) => fs.existsSync(at(`${name}.json`)));

/**
 * All that a child is given. Inheriting vitest's environment would let an
 * env-based guard keep the import test below quiet for the wrong reason.
 */
const BARE = { PATH: process.env.PATH ?? "" };

/** The variables test runners and build systems are known to set. */
const UNDER_TEST = { VITEST: "1", NODE_ENV: "test" };

describe("CWE-489: the environment cannot switch a tool off", () => {
  it("finds the tools", () => {
    expect(tools).toEqual(expect.arrayContaining(["cp", "rm", "tar", "xargs", "yes"]));
  });

  /** Start `script` under tsx, as a user would, and ask for its help. */
  const help = (script: string) =>
    spawnSync(process.execPath, ["--import", TSX, script, "--help"], {
      env: { ...BARE, ...UNDER_TEST },
      encoding: "utf-8",
      timeout: 30_000,
    });
  const answers = (tool: string) => ({ status: 0, stdout: expect.stringContaining(tool) });

  it.each(tools)("%s answers --help with VITEST=1", (tool) => {
    expect(help(at(`src/${tool}.ts`))).toMatchObject(answers(tool));
  }, 40_000);

  /**
   * The tools that decide whether to run. Written out, so that a tool cannot
   * drop off the list (and out of these tests) unnoticed. The rest call
   * `main()` unconditionally and have no guard to get wrong.
   */
  const GUARDED = [
    "chmod", "chown", "cmp", "comm", "cp", "cut", "df", "diff", "du", "env",
    "grep", "groups", "id", "join", "logname", "ls", "md5sum", "mv", "nproc",
    "paste", "sha256sum", "sleep", "sort", "split", "tar", "tty", "uname",
    "whoami", "xargs", "yes",
  ];
  const source = (file: string) => fs.readFileSync(at(`src/${file}`), "utf-8");

  it("guards exactly these tools, and never by the environment", () => {
    const guarded = tools.filter((tool) => /(isEntry|runAsProgram)\(import\.meta\.url/.test(source(`${tool}.ts`)));
    expect(guarded.sort()).toEqual(GUARDED);
    for (const file of fs.readdirSync(at("src"))) {
      expect(source(file), file).not.toMatch(/VITEST|NODE_ENV/);
      expect(source(file), file).not.toMatch(/^\s*if\s*\(.*process\.env/m);
    }
  });

  // tsx runs `cp.ts` when asked for `cp.js`, which must not then be a no-op.
  it.each(GUARDED)("%s runs when started by its .js name", (tool) => {
    expect(help(at(`src/${tool}.js`))).toMatchObject(answers(tool));
  }, 40_000);

  // The same file, loaded but not the program, is mute.
  it.each(GUARDED)("%s does nothing when only imported", (tool) => {
    const url = pathToFileURL(at(`src/${tool}.ts`)).href;
    const child = spawnSync(
      process.execPath,
      ["--import", TSX, "--input-type=module", "--eval", `await import(${JSON.stringify(url)})`, "--", "--help"],
      { env: BARE, encoding: "utf-8", timeout: 30_000 },
    );
    expect(child).toMatchObject({ status: 0, stdout: "", stderr: "" });
  }, 40_000);
});
