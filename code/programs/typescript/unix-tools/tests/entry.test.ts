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

/** The variables test runners and build systems are known to set. */
const UNDER_TEST = { VITEST: "1", NODE_ENV: "test" };

describe("CWE-489: the environment cannot switch a tool off", () => {
  it("finds the tools", () => {
    expect(tools).toEqual(expect.arrayContaining(["cp", "rm", "tar", "xargs", "yes"]));
  });

  it.each(tools)("%s answers --help with VITEST=1", (tool) => {
    const child = spawnSync(process.execPath, ["--import", TSX, at(`src/${tool}.ts`), "--help"], {
      env: { ...process.env, ...UNDER_TEST },
      encoding: "utf-8",
      timeout: 30_000,
    });
    expect(child).toMatchObject({ status: 0, stdout: expect.stringContaining(tool) });
  }, 40_000);

  // Importing a guarded tool must not run it: the same file, loaded but not
  // the program, is mute. (The other tools call `main()` unconditionally and
  // have no guard to get wrong.)
  const source = (tool: string) => fs.readFileSync(at(`src/${tool}.ts`), "utf-8");
  const guarded = tools.filter((tool) => /(isEntry|runAsProgram)\(import\.meta\.url/.test(source(tool)));

  it("guards the file-changing tools and tar, and asks no test variable", () => {
    expect(guarded).toEqual(expect.arrayContaining(["chmod", "chown", "cp", "mv", "split", "tar"]));
    for (const file of fs.readdirSync(at("src"))) {
      expect(fs.readFileSync(at(`src/${file}`), "utf-8"), file).not.toMatch(/VITEST|NODE_ENV/);
    }
  });

  it.each(guarded)("%s does nothing when only imported", (tool) => {
    const url = pathToFileURL(at(`src/${tool}.ts`)).href;
    const child = spawnSync(
      process.execPath,
      ["--import", TSX, "--input-type=module", "--eval", `await import(${JSON.stringify(url)})`, "--", "--help"],
      { encoding: "utf-8", timeout: 30_000 },
    );
    expect(child).toMatchObject({ status: 0, stdout: "", stderr: "" });
  }, 40_000);
});
