/**
 * real-cli.test.ts -- the real-CLI tests do not depend on the caller's
 * environment (#24045). See `real-cli.ts`.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { childEnvironment, spawnReal, TEST_PATH } from "./real-cli.js";

const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;
const ENV = fileURLToPath(new URL("../src/env.ts", import.meta.url));

let dir = "";
/** A parent that would spoil any child that took after it. */
let poisoned: NodeJS.ProcessEnv;

beforeAll(() => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), "real-cli-"));
  // A `sh` of its own, first on the parent's PATH.
  fs.mkdirSync(`${dir}/bogus`);
  fs.writeFileSync(`${dir}/bogus/sh`, "#!/bin/sh\necho BOGUS\n", { mode: 0o755 });
  poisoned = {
    PATH: `${dir}/bogus:${TEST_PATH}`,
    LD_PRELOAD: "/nonexistent.so",
    NODE_OPTIONS: "--require=/nonexistent",
    // What a variable that is not UTF-8 looks like once Node has read it.
    STRAY: "caf\uFFFD",
  };
});
afterAll(() => {
  fs.rmSync(dir, { recursive: true, force: true });
});

/** `env sh -c 'echo ran'`: refused by `env` if any variable is lossy. */
const run = (options: { env?: NodeJS.ProcessEnv } = {}) =>
  spawnReal(process.execPath, ["--import", TSX, ENV, "sh", "-c", "echo ran"], {
    cwd: dir,
    parent: poisoned,
    encoding: "utf-8",
    timeout: 30_000,
    ...options,
  });

describe.skipIf(process.platform === "win32")("a poisoned parent environment", () => {
  it("does not reach the child", () => {
    const result = run();
    expect([result.status, result.stdout, result.stderr]).toEqual([0, "ran\n", ""]);
  }, 40_000);

  // The control: the same stray variable, handed over, stops the case.
  it("would have stopped it, had it got there", () => {
    const result = run({ env: { STRAY: poisoned.STRAY } });
    expect([result.status, result.stdout]).toEqual([126, ""]);
    expect(result.stderr).toContain("'STRAY'");
  }, 40_000);
});

describe("childEnvironment", () => {
  const fixed = { PATH: TEST_PATH, HOME: "/h", LC_ALL: "C", TZ: "UTC" };

  it("is exactly the fixed variables, whatever the parent holds", () => {
    expect(childEnvironment("/h", {}, poisoned, "linux")).toEqual(fixed);
    expect(childEnvironment("/h", {}, { SystemRoot: "C:\\W" }, "linux")).toEqual(fixed);
  });

  it("takes SystemRoot from the parent on Windows alone", () => {
    expect(childEnvironment("/h", {}, { SystemRoot: "C:\\W", X: "1" }, "win32")).toEqual({
      ...fixed,
      SystemRoot: "C:\\W",
    });
    expect(childEnvironment("/h", {}, {}, "win32")).toEqual(fixed);
  });

  it("lets a case add to and override them", () => {
    expect(childEnvironment("/h", { PATH: "/p", A: "1" }, poisoned)).toMatchObject({ PATH: "/p", A: "1" });
  });
});

// This catches accidental imports only: `from` or `import()` of
// `child_process` in a `.ts` file under `tests/`. It misses
// `createRequire(...)("child_process")`, `process.getBuiltinModule`,
// `vi.importActual`, a bare side-effect import, and files that are not `.ts`.
describe("no test starts a process by another route", () => {
  it("only real-cli.ts imports child_process", () => {
    const here = fileURLToPath(new URL(".", import.meta.url));
    const offenders = fs
      .readdirSync(here, { recursive: true, encoding: "utf-8" })
      .filter((file) => file.endsWith(".ts") && file !== "real-cli.ts")
      .filter((file) =>
        /(?:from|import\()\s*["'](?:node:)?child_process["']/.test(fs.readFileSync(path.join(here, file), "utf-8")),
      );
    expect(offenders).toEqual([]);
  });
});
