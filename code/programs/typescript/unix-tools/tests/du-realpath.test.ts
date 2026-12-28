/**
 * du-realpath.test.ts -- wrong answers from `du`, `realpath` and `cut` (#24032).
 *
 * Each expectation is what GNU coreutils 9.4 prints for the same command in
 * the same tree. `du`'s sizes are left out: it reports apparent sizes, and
 * only WHICH entries are listed is checked here.
 *
 * The tree:
 *
 *     d/f  d/sub/g  d/sub/deep/h          files
 *     d2/
 *     dang  -> nowhere                    the last name is missing
 *     dang2 -> d/newfile                  likewise, through a directory
 *     chain -> dang                       likewise, through a link
 *     ts    -> d/nx/                      likewise, written with a slash
 *     mid   -> d/nx/y                     a name in the middle is missing
 *     tf    -> d/f/                       a file used as a directory
 *     loop  -> loop
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { spawnReal } from "./real-cli.js";
import type { ToolHost } from "../src/tool-io.js";
import { run as du } from "../src/du.js";
import { run as realpath } from "../src/realpath.js";
import { run as cut } from "../src/cut.js";

const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;
const script = (tool: string) => fileURLToPath(new URL(`../src/${tool}.ts`, import.meta.url));

let dir = "";

beforeAll(() => {
  dir = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), "du-realpath-")));
  fs.mkdirSync(`${dir}/d/sub/deep`, { recursive: true });
  fs.mkdirSync(`${dir}/d2`);
  for (const file of ["d/f", "d/sub/g", "d/sub/deep/h"]) fs.writeFileSync(`${dir}/${file}`, "x\n");
  for (const [name, target] of [
    ["dang", "nowhere"],
    ["dang2", "d/newfile"],
    ["chain", "dang"],
    ["ts", "d/nx/"],
    ["mid", "d/nx/y"],
    ["tf", "d/f/"],
    ["loop", "loop"],
  ]) {
    fs.symlinkSync(target, `${dir}/${name}`);
  }
});
afterAll(() => {
  fs.rmSync(dir, { recursive: true, force: true });
});

class Exited extends Error {}

/** Run a tool in this process. `@` in a word stands for the tree. */
function invoke(run: (host: ToolHost) => void, argv: string[]) {
  let out = "";
  let err = "";
  const host = {
    argv: argv.map((word) => word.replace("@", dir)),
    cwd: () => dir,
    platform: process.platform,
    env: {},
    stdout: { write: (text: string) => void (out += text) },
    stderr: { write: (text: string) => void (err += text) },
    readStandardInput: () => Buffer.from("abc\n"),
    isStandardInput: () => "no",
    exitCode: 0,
    exit: (status?: number) => {
      host.exitCode = status ?? host.exitCode;
      throw new Exited();
    },
  };
  try {
    run(host as unknown as ToolHost);
  } catch (e) {
    if (!(e instanceof Exited)) throw e;
  }
  return { code: host.exitCode, out, err };
}

/** Start the real program in the tree. One program start each. */
const real = (tool: string, ...words: string[]) => {
  const got = spawnReal(process.execPath, ["--import", TSX, script(tool), ...words], {
    cwd: dir,
    encoding: "utf-8",
    timeout: 30_000,
  });
  return { code: got.status, out: got.stdout, err: got.stderr };
};

/** The paths `du` listed, without their sizes, in a settled order. */
const listed = (out: string) =>
  out
    .split("\n")
    .filter(Boolean)
    .map((line) => line.split("\t")[1].replace(`${dir}/`, ""))
    .sort();

const posix = process.platform !== "win32";

const DIRECTORIES = ["d", "d/sub", "d/sub/deep"];
const EVERYTHING = ["d", "d/f", "d/sub", "d/sub/deep", "d/sub/deep/h", "d/sub/g"];
const TRY = "Try 'du --help' for more information.\n";

describe("du lists what GNU du lists", () => {
  it.each<[string[], string[]]>([
    [["d"], DIRECTORIES],
    [["-a", "d"], EVERYTHING],
    [["-d", "0", "d"], ["d"]],
    [["--max-depth=0", "d"], ["d"]],
    [["-d", "1", "d"], ["d", "d/sub"]],
    [["-a", "-d", "1", "d"], ["d", "d/f", "d/sub"]],
    [["-d", "-1", "d"], DIRECTORIES],
    [["-s", "d"], ["d"]],
    // A file that is named is always listed.
    [["d/f"], ["d/f"]],
    [["-s", "d/f"], ["d/f"]],
    [["-a", "d/f"], ["d/f"]],
  ])("du %j", (args, paths) => {
    // `du` reads its operands against the process's directory, which a test
    // does not change, so they are written from the root of the tree.
    const got = invoke(du, ["du", ...args.map((word) => word.replace(/^d\b/, "@/d"))]);
    expect([got.code, got.err]).toEqual([0, ""]);
    expect(listed(got.out)).toEqual(paths);
  });

  it("warns that -s -d0 says one thing twice", () => {
    const got = invoke(du, ["du", "-s", "-d", "0", "@/d"]);
    expect([got.code, got.err]).toEqual([0, "du: warning: summarizing is the same as using --max-depth=0\n"]);
    expect(listed(got.out)).toEqual(["d"]);
  });

  it.each<[string[], string]>([
    [["-s", "-d", "1", "d"], `du: warning: summarizing conflicts with --max-depth=1\n${TRY}`],
    [["-s", "-d", "-1", "d"], `du: warning: summarizing conflicts with --max-depth=-1\n${TRY}`],
    [["-s", "-a", "d"], `du: cannot both summarize and show all entries\n${TRY}`],
  ])("du %j is refused", (args, err) => {
    expect(invoke(du, ["du", ...args.map((word) => word.replace(/^d$/, "@/d"))])).toEqual({ code: 1, out: "", err });
  });

  it("says which operand it cannot reach, and lists the others", () => {
    const got = invoke(du, ["du", "-c", "@/nope", "@/d/f/x", "@/d/f", ""]);
    expect(got.code).toBe(1);
    expect(got.err).toBe(
      `du: cannot access '${dir}/nope': No such file or directory\n` +
        `du: cannot access '${dir}/d/f/x': Not a directory\n` +
        "du: invalid zero-length file name\n",
    );
    expect(got.out.split("\n").map((line) => line.split("\t")[1])).toEqual([`${dir}/d/f`, "total", undefined]);
  });

  it("lists every directory, as a program", () => {
    const got = real("du", "d");
    expect([got.code, got.err]).toEqual([0, ""]);
    expect(listed(got.out)).toEqual(DIRECTORIES);
  }, 40_000);
});

describe.skipIf(!posix)("realpath lets only the last name be missing", () => {
  it.each<[string, string]>([
    ["missing", "missing"],
    ["d/missing", "d/missing"],
    ["missing/", "missing"],
    ["d/missing///", "d/missing"],
    ["dang", "nowhere"],
    ["dang/", "nowhere"],
    ["dang2", "d/newfile"],
    ["chain", "nowhere"],
    ["ts", "d/nx"],
    ["d/sub/../missing", "d/missing"],
  ])("realpath %s", (operand, answer) => {
    expect(invoke(realpath, ["realpath", operand])).toEqual({ code: 0, out: `${dir}/${answer}\n`, err: "" });
  });

  const NONE = "No such file or directory";
  const FILE = "Not a directory";

  it.each([
    ["missing/x", NONE],
    ["missing/.", NONE],
    ["missing/..", NONE],
    ["d/missing/..", NONE],
    ["dang/x", NONE],
    ["mid", NONE],
    ["d/f/x", FILE],
    ["d/f/", FILE],
    ["d/f/..", FILE],
    ["tf", FILE],
    ["loop", "Too many levels of symbolic links"],
  ])("realpath %s fails", (operand, why) => {
    const err = `realpath: ${operand}: ${why}\n`;
    expect(invoke(realpath, ["realpath", operand])).toEqual({ code: 1, out: "", err });
  });

  // Decoded, the target is another name: nothing may be said about it (#24007).
  it.runIf(process.platform === "linux").each([
    ["a link to a missing name that is not UTF-8", [0x63, 0xe9]],
    ["a link through a missing name that is not UTF-8", [0x63, 0xe9, 0x2f, 0x78]],
  ])("refuses %s", (_, target) => {
    fs.symlinkSync(Buffer.from(target), `${dir}/lossy`);
    try {
      const got = invoke(realpath, ["realpath", "lossy"]);
      expect([got.code, got.out]).toEqual([1, ""]);
    } finally {
      fs.unlinkSync(`${dir}/lossy`);
    }
  });

  it("-e still wants the last name", () => {
    expect(invoke(realpath, ["realpath", "-e", "missing"]).code).toBe(1);
  });

  it("-m still wants nothing", () => {
    expect(invoke(realpath, ["realpath", "-m", "missing/x"]).out).toBe(`${dir}/missing/x\n`);
  });

  it("allows it in --relative-to as well", () => {
    expect(invoke(realpath, ["realpath", "--relative-to=nope", "d"]).out).toBe("../d\n");
  });

  it("names a --relative-to it cannot resolve, and prints nothing", () => {
    const got = invoke(realpath, ["realpath", "-q", "--relative-to=no/pe", "d", "d2"]);
    expect([got.code, got.out]).toEqual([1, ""]);
    expect(got.err).toContain("realpath: no/pe: ");
  });

  it("answers for a missing name, as a program", () => {
    expect(real("realpath", "missing")).toEqual({ code: 0, out: `${dir}/missing\n`, err: "" });
  }, 40_000);
});

describe("realpath refuses an empty name", () => {
  const NONE = "realpath: '': No such file or directory\n";

  it.each<string[]>([[], ["-e"], ["-m"], ["-s"]])("with %j", (...flags) => {
    expect(invoke(realpath, ["realpath", ...flags, ""])).toEqual({ code: 1, out: "", err: NONE });
  });

  it("says nothing with -q, and still fails", () => {
    expect(invoke(realpath, ["realpath", "-q", ""])).toEqual({ code: 1, out: "", err: "" });
  });

  it("goes on to the other operands", () => {
    const got = invoke(realpath, ["realpath", "d", "", "d2"]);
    expect(got).toEqual({ code: 1, out: `${dir}/d\n${dir}/d2\n`, err: NONE });
  });

  it.each(["--relative-to=", "--relative-base="])("as %s, before printing anything", (option) => {
    expect(invoke(realpath, ["realpath", "-q", option, "d"])).toEqual({ code: 1, out: "", err: NONE });
  });

  it("as a program", () => {
    expect(real("realpath", "")).toEqual({ code: 1, out: "", err: NONE });
  }, 40_000);
});

// The same mistake as du's: an option that was not given arrives as `null`.
describe("cut puts nothing between ranges unless asked", () => {
  it.each<[string[], string]>([
    [["-c", "1,3"], "ac\n"],
    [["-b", "1,3"], "ac\n"],
    [["-c", "2", "--complement"], "ac\n"],
    [["-c", "1,3", "--output-delimiter=:"], "a:c\n"],
  ])("cut %j", (args, out) => {
    fs.writeFileSync(`${dir}/line`, "abc\n");
    expect(invoke(cut, ["cut", ...args, "@/line"])).toEqual({ code: 0, out, err: "" });
  });

  it("as a program", () => {
    fs.writeFileSync(`${dir}/line`, "abc\n");
    expect(real("cut", "-c1,3", "line")).toEqual({ code: 0, out: "ac\n", err: "" });
  }, 40_000);
});
