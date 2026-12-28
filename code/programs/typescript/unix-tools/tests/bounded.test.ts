/**
 * bounded.test.ts -- input that never ends, output that cannot be written, and
 * the smaller things left of #23067.
 *
 * Caps are made small in-process, through `host.limits`. The real programs run
 * under the real cap, against `/dev/zero`, which reaches it in a second or so,
 * and every one has a time limit: none of these can hang a run.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { spawnReal } from "./real-cli.js";
import {
  atMost,
  CHUNK,
  eachChunk,
  MAX_INPUT,
  memoryInput,
  openInput,
  readInput,
  readStatus,
  TooLarge,
  type InputOps,
  type Limits,
} from "../src/input.js";
import { BROKEN_PIPE, descriptorWriter, writeErrorLine } from "../src/output.js";
import { findOnPath } from "../src/path-lookup.js";
import { createToolHost, runAsProgram, runAsTool, type HostProcess, type Process } from "../src/node-io.js";
import type { ToolHost } from "../src/tool-io.js";
import { run as cat } from "../src/cat.js";
import { compareStreams, run as cmp } from "../src/cmp.js";
import { run as comm } from "../src/comm.js";
import { run as cut } from "../src/cut.js";
import { run as df, systemDfFrom } from "../src/df.js";
import { run as diff } from "../src/diff.js";
import { run as env } from "../src/env.js";
import { grepFile, run as grep } from "../src/grep.js";
import { run as head } from "../src/head.js";
import { run as join } from "../src/join.js";
import { run as md5sum } from "../src/md5sum.js";
import { run as paste } from "../src/paste.js";
import { run as sha256sum } from "../src/sha256sum.js";
import { run as sort } from "../src/sort.js";
import { run as tail } from "../src/tail.js";
import { run as tee } from "../src/tee.js";
import { run as uniq } from "../src/uniq.js";
import { run as wc } from "../src/wc.js";
import { executeCommand, run as xargs } from "../src/xargs.js";

const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;
const script = (tool: string) => fileURLToPath(new URL(`../src/${tool}.ts`, import.meta.url));
const linux = process.platform === "linux";
const posix = process.platform !== "win32";

let dir = "";
const at = (name: string) => `${dir}/${name}`;

beforeAll(() => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), "bounded-"));
  fs.writeFileSync(at("ten"), "123456789\n");
  fs.writeFileSync(at("lines"), "aa\nb\nab\n");
  fs.writeFileSync(at("dup"), "k 1\nk 2\nk 3\n");
  fs.mkdirSync(at("sub"));
});
afterAll(() => fs.rmSync(dir, { recursive: true, force: true }));

/** Not an `Error`: the tools report those, and an exit is not one. */
class Exited {}

/** Run a tool in this process. */
function invoke(
  run: (host: ToolHost) => unknown,
  argv: string[],
  {
    limits,
    stdin = "",
    full = false,
    output,
  }: { limits?: Limits; stdin?: string; full?: boolean; output?: string } = {},
) {
  let out = "";
  let err = "";
  const host = {
    argv,
    cwd: () => dir,
    platform: process.platform,
    env: {},
    limits,
    // Standard output is `output`, when a test says so; the rest are real.
    identify: (fd: number) => {
      if (fd === 1 && output === undefined) return null;
      const stat = fd === 1 ? fs.statSync(output!, { bigint: true }) : fs.fstatSync(fd, { bigint: true });
      return { dev: stat.dev, ino: stat.ino, size: stat.size, regular: stat.isFile() };
    },
    stdout: { write: (text: string | Buffer) => ((out += String(text)), !full) },
    stderr: { write: (text: string) => void (err += text) },
    readStdin: () => Buffer.from(stdin),
    readDevStdin: () => Buffer.from(stdin),
    readFile: (name: string | Buffer) => readInput(name, { max: limits?.maxInput }),
    exitCode: 0 as number,
    exit: (status?: number): never => {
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

/** Start the real program in the scratch directory, never for long. */
const real = (tool: string, ...words: string[]) => {
  const got = spawnReal(process.execPath, ["--import", TSX, script(tool), ...words], {
    cwd: dir,
    encoding: "utf-8",
    timeout: 30_000,
    maxBuffer: 1 << 24,
  });
  return { code: got.status, out: got.stdout, err: got.stderr };
};

/** A shell line in which `$1` onwards runs the tool. */
const shell = (line: string, tool: string) => {
  const got = spawnReal("bash", ["-c", line, "bash", process.execPath, "--import", TSX, script(tool)], {
    cwd: dir,
    encoding: "utf-8",
    timeout: 30_000,
  });
  return { code: got.status, out: got.stdout, err: got.stderr };
};

/** An `InputOps` over pieces, for what a real file cannot be made to do. */
const pieces = (
  given: Array<string | NodeJS.ErrnoException>,
  stat: { isFile(): boolean; isCharacterDevice(): boolean; size: number } | null,
): InputOps & { closed: number } => ({
  closed: 0,
  open: () => 3,
  fstat() {
    if (stat === null) throw new Error("no fstat");
    return stat;
  },
  read(_, buffer) {
    const next = given.shift() ?? "";
    if (typeof next !== "string") throw next;
    return buffer.write(next);
  },
  readAll: () => Buffer.from("all"),
  close() {
    this.closed++;
  },
});

const errno = (code: string) => Object.assign(new Error(code), { code });
const pipe = { isFile: () => false, isCharacterDevice: () => false, size: 0 };

describe("input.ts", () => {
  it("waits for a pipe with nothing yet, and knows the Windows end", () => {
    const ops = pieces([errno("EAGAIN"), "ab", errno("EOF")], pipe);
    expect(String(readInput("p", {}, ops))).toBe("ab");
    expect(ops.closed).toBe(1);
  });

  it("passes on any other failure, having closed", () => {
    const ops = pieces([errno("EIO")], pipe);
    expect(() => readInput("p", {}, ops)).toThrow("EIO");
    expect(ops.closed).toBe(1);
  });

  it("caps what cannot be described, except on standard input's descriptor", () => {
    expect(() => readInput("p", { max: 1 }, pieces(["ab"], null))).toThrow(TooLarge);
    const ops = pieces(["ab"], null);
    expect(() => openInput(0, { max: 1 }, ops).read(Buffer.alloc(8))).toThrow(TooLarge);
  });

  it.each([
    ["all", { isFile: () => true, isCharacterDevice: () => false, size: 9 }, true],
    ["special", { isFile: () => true, isCharacterDevice: () => false, size: 9 }, false],
    ["special", pipe, true],
    ["device", pipe, false],
    ["device", { isFile: () => false, isCharacterDevice: () => true, size: 0 }, true],
  ] as const)("limit %s of %o refuses: %s", (limit, stat, refused) => {
    const read = () => readInput("p", { max: 4, limit }, pieces(["123456789"], stat));
    if (refused) expect(read).toThrow(TooLarge);
    else expect(read().length).toBeGreaterThan(0);
  });

  it("allows exactly the cap", () => {
    expect(readInput(at("ten"), { max: 10, limit: "all" }).length).toBe(10);
    expect(() => readInput(at("ten"), { max: 9, limit: "all" })).toThrow(TooLarge);
    expect(MAX_INPUT).toBe(268435456);
  });

  it("stops as soon as there is enough", () => {
    const ops = pieces(["ab", "cd", "ef"], pipe);
    expect(String(readInput("p", { enough: () => true }, ops))).toBe("ab");
  });

  it("reads bytes in hand like a stream, and stops when told", () => {
    const seen: number[] = [];
    eachChunk(memoryInput(Buffer.alloc(CHUNK * 2 + 1)), (c) => (seen.push(c.length), seen.length < 2));
    expect(seen).toEqual([CHUNK, CHUNK]);
  });

  it("names the file, and gives status 2", () => {
    expect(new TooLarge("f").path).toBe("f");
    expect(new TooLarge(0).path).toBeUndefined();
    expect([readStatus(new TooLarge()), readStatus(new Error()), readStatus(new Error(), 7)]).toEqual([2, 1, 7]);
  });
});

describe.skipIf(!linux)("an input that never ends, injected", () => {
  const limits = { maxInput: 1000 };

  it.each<[string, (host: ToolHost) => unknown, string[]]>([
    ["cat", cat, ["cat", "-n", "/dev/zero"]],
    ["comm", comm, ["comm", "/dev/zero", "/dev/zero"]],
    ["cut", cut, ["cut", "-c1", "/dev/zero"]],
    ["diff", diff, ["diff", "/dev/zero", "/dev/null"]],
    ["grep", grep, ["grep", "x", "/dev/zero"]],
    ["head", head, ["head", "-n1", "/dev/zero"]],
    ["join", join, ["join", "/dev/zero", "/dev/null"]],
    ["md5sum", md5sum, ["md5sum", "/dev/zero"]],
    ["paste", paste, ["paste", "/dev/zero"]],
    ["sha256sum", sha256sum, ["sha256sum", "/dev/zero"]],
    ["sort", sort, ["sort", "/dev/zero"]],
    ["tail", tail, ["tail", "/dev/zero"]],
    ["uniq", uniq, ["uniq", "/dev/zero"]],
    ["wc", wc, ["wc", "/dev/zero"]],
    ["xargs", xargs, ["xargs", "-a", "/dev/zero", "true"]],
  ])("%s refuses it with status 2", (tool, run, argv) => {
    const got = invoke(run, argv, { limits });
    expect([got.code, got.err]).toEqual([2, `${tool}: /dev/zero: input too large\n`]);
  });

  it("cmp of two refuses them; of one and a file, stops at the file's end", () => {
    expect(invoke(cmp, ["cmp", "/dev/zero", "/dev/zero"], { limits })).toMatchObject({
      code: 2,
      err: "cmp: /dev/zero: input too large\n",
    });
    expect(invoke(cmp, ["cmp", "/dev/zero", at("ten")], { limits: { maxInput: CHUNK } }).code).toBe(1);
  });

  it("cat copies up to the cap, then says so", () => {
    const got = invoke(cat, ["cat", "/dev/zero"], { limits: { maxInput: CHUNK } });
    expect([got.code, got.out.length]).toEqual([2, CHUNK]);
  });

  it("head takes what it needs and no more", () => {
    expect(invoke(head, ["head", "-c", "4", "/dev/zero"], { limits: { maxInput: CHUNK } })).toEqual({ code: 0, out: "\0\0\0\0", err: "" });
  });
});

describe("caps on files", () => {
  const limits = { maxInput: 9 };

  it.each<[string, (host: ToolHost) => unknown]>([
    ["sort", sort],
    ["uniq", uniq],
    ["paste", paste],
  ])("%s caps an ordinary file, which it must hold", (tool, run) => {
    expect(invoke(run, [tool, at("ten")], { limits })).toMatchObject({
      code: 2,
      err: `${tool}: ${at("ten")}: input too large\n`,
    });
  });

  it("wc reads an ordinary file whole, whatever its size", () => {
    expect(invoke(wc, ["wc", "-c", at("ten")], { limits }).out).toContain("10 ");
  });

  it("grep refuses a line past the cap", () => {
    expect(invoke(grep, ["grep", "1", at("ten")], { limits: { maxInput: 8 } })).toMatchObject({
      code: 2,
      err: `grep: ${at("ten")}: input too large\n`,
    });
    expect(invoke(grep, ["grep", "1", at("ten")], { limits }).out).toBe("123456789\n");
  });
});

describe("join makes only so many pairs", () => {
  const words = () => ["join", at("dup"), at("dup")];

  it.each([{ maxPairs: 8 }, { maxInput: 30 }])("%o is past it", (limits) => {
    const got = invoke(join, words(), { limits });
    expect([got.code, got.out, got.err]).toEqual([2, "", "join: output too large\n"]);
  });

  it("nine pairs fit in nine", () => {
    expect(invoke(join, words(), { limits: { maxPairs: 9 } }).out.split("\n")).toHaveLength(10);
  });
});

describe("cmp a piece at a time", () => {
  const options = { list: false, silent: false, printBytes: false, skipBytes: 0, maxBytes: 0 };
  const big = Buffer.alloc(CHUNK * 2 + 10, "a\n");
  const compare = (a: Buffer, b: Buffer, more = {}) => {
    const diffs: number[] = [];
    const got = compareStreams(memoryInput(a), memoryInput(b), { ...options, ...more }, (d) => {
      diffs.push(d.byteNumber);
    });
    return { ...got, diffs };
  };
  const changed = (at: number) => {
    const copy = Buffer.from(big);
    copy[at] = 0x5a;
    return copy;
  };

  it("finds a difference in a later piece, with its line", () => {
    expect(compare(big, changed(CHUNK + 4)).firstDiff).toMatchObject({ byteNumber: CHUNK + 5, lineNumber: CHUNK / 2 + 3 });
    expect(compare(big, big).identical).toBe(true);
  });

  it("says which ended first, and after how much", () => {
    expect(compare(big.subarray(0, CHUNK + 1), big)).toMatchObject({ eofFile: 1, bytes: CHUNK + 1, lines: CHUNK / 2 + 1 });
    expect(compare(big, big.subarray(0, CHUNK))).toMatchObject({ eofFile: 2, bytes: CHUNK });
  });

  it.each([
    [{ skipBytes: CHUNK + 1 }, true],
    [{ maxBytes: CHUNK }, true],
    [{ maxBytes: CHUNK + 5 }, false],
    [{ skipBytes: big.length + 5 }, true],
  ])("%o: identical is %s", (more, identical) => {
    expect(compare(big.subarray(0, CHUNK + 2), changed(CHUNK + 4).subarray(0, CHUNK + 2), more).identical).toBe(true);
    expect(compare(big, changed(CHUNK + 4), more).identical).toBe(identical && !("skipBytes" in more && more.skipBytes <= CHUNK + 4));
  });

  it("lists every difference, and stops when told", () => {
    expect(compare(big, changed(3), { list: true }).diffs).toEqual([4]);
    let told = 0;
    compareStreams(memoryInput(Buffer.from("aaa")), memoryInput(Buffer.from("bbb")), { ...options, list: true }, () => {
      told++;
      return false;
    });
    expect(told).toBe(1);
  });

  it("lists for a caller that wants no list", () => {
    const got = compareStreams(memoryInput(Buffer.from("ab")), memoryInput(Buffer.from("cd")), { ...options, list: true });
    expect(got.firstDiff?.byteNumber).toBe(1);
    expect(invoke(cmp, ["cmp", "-l", "-s", at("ten"), "-"], { stdin: "x" })).toEqual({ code: 1, out: "", err: "" });
  });

  it("prints the list, or nothing when silent", () => {
    expect(invoke(cmp, ["cmp", "-l", at("ten"), "-"], { stdin: "1x3456789\n" }).out).toBe("     2  62 170\n");
    expect(invoke(cmp, ["cmp", "-s", at("ten"), "-"], { stdin: "x" })).toEqual({ code: 1, out: "", err: "" });
  });
});

describe("grep goes on past a file it cannot read", () => {
  it("reports it, searches the rest and exits 2", () => {
    const got = invoke(grep, ["grep", "ab", at("none"), at("sub"), at("lines")]);
    expect(got).toEqual({
      code: 2,
      out: `${at("lines")}:ab\n`,
      err: `grep: ${at("none")}: No such file or directory\ngrep: ${at("sub")}: Is a directory\n`,
    });
  });

  it.each([
    [["-c"], "1\n"],
    [["-n"], "3:ab\n"],
    [["-o"], "ab\n"],
    [["-l"], "LINES\n"],
    [["-m", "1", "-v"], "aa\n"],
    [["-L"], ""],
  ])("%j still answers as before", (flags, out) => {
    expect(invoke(grep, ["grep", ...flags, "ab", at("lines")]).out).toBe(out.replace("LINES", at("lines")));
  });

  it("stops when output takes no more", () => {
    expect(invoke(grep, ["grep", "a", at("lines"), at("lines")], { full: true }).out).toBe(`${at("lines")}:aa\n`);
  });

  it("grepFile gathers the matches, a last line without a newline too", () => {
    fs.writeFileSync(at("open"), "x\ny");
    const opts = { maxCount: null } as Parameters<typeof grepFile>[2];
    expect(grepFile(at("open"), /y/, opts)).toEqual([{ lineNumber: 2, line: "y", matches: [] }]);
  });
});

describe("tee copies a piece at a time", () => {
  it("goes on to the files when standard output is gone", () => {
    const got = invoke(tee, ["tee", at("copy")], { stdin: "data", full: true });
    expect([got.code, fs.readFileSync(at("copy"), "utf-8")]).toEqual([0, "data"]);
  });

  it.skipIf(!linux)("drops a file that cannot be written, and keeps the others", () => {
    const got = invoke(tee, ["tee", "/dev/full", at("kept")], { stdin: "data" });
    expect([got.code, got.out, got.err]).toEqual([1, "data", "tee: /dev/full: No space left on device\n"]);
    expect(fs.readFileSync(at("kept"), "utf-8")).toBe("data");
  });
});

describe("an input that is also the output", () => {
  const self = () => {
    fs.writeFileSync(at("self"), "abc\n");
    return at("self");
  };

  it("atMost ends where it is told to", () => {
    const seen: string[] = [];
    const input = atMost(memoryInput(Buffer.from("abcdef")), 4);
    eachChunk(input, (chunk) => void seen.push(String(chunk)));
    expect([seen.join(""), input.read(Buffer.alloc(4))]).toEqual(["abcd", 0]);
  });

  it.each([[[]], [["-n"]]])("cat %j leaves it out, and goes on", (flags) => {
    const got = invoke(cat, ["cat", ...flags, self(), at("ten")], { output: at("self") });
    expect([got.code, got.err]).toEqual([1, `cat: ${at("self")}: input file is output file\n`]);
    expect(got.out).toContain("123456789");
    expect(got.out).not.toContain("abc");
  });

  it("cat copies an empty one, which cannot feed itself", () => {
    fs.writeFileSync(at("empty"), "");
    expect(invoke(cat, ["cat", at("empty")], { output: at("empty") })).toEqual({ code: 0, out: "", err: "" });
  });

  it.each([[[]], [["-n"]], [["-m", "2"]]])("grep %j refuses it with 2, and searches the rest", (flags) => {
    const got = invoke(grep, ["grep", ...flags, "a", self(), at("lines")], { output: at("self") });
    expect([got.code, got.err]).toEqual([2, `grep: ${at("self")}: input file is also the output\n`]);
    expect(got.out).toContain("aa");
  });

  it.each([[["-c"]], [["-l"]], [["-L"]], [["-m", "1"]]])("grep %j cannot feed itself, so reads it", (flags) => {
    expect(invoke(grep, ["grep", ...flags, "a", self()], { output: at("self") }).err).toBe("");
  });

  /** The host, with standard input redirected from `file`. */
  const redirected = (run: (host: ToolHost) => unknown, file: string) => (host: ToolHost) =>
    run(Object.assign(host, { openStdin: () => openInput(file) }));

  it("cat -n leaves out standard input too", () => {
    const run = (host: ToolHost) => {
      const stat = fs.statSync(at("self"), { bigint: true });
      const same = { dev: stat.dev, ino: stat.ino, size: stat.size, regular: true };
      return cat(Object.assign(host, { identify: () => same }));
    };
    self();
    expect(invoke(run, ["cat", "-n", "-"], { stdin: "abc\n" })).toEqual({
      code: 1,
      out: "",
      err: "cat: -: input file is output file\n",
    });
  });

  it("tee -a copies its own input once", () => {
    const got = invoke(redirected(tee, self()), ["tee", "-a", at("self")]);
    expect([got.out, fs.readFileSync(at("self"), "utf-8")]).toEqual(["abc\n", "abc\nabc\n"]);
  });

  it("cmp reads its output only as far as it went", () => {
    const got = invoke(cmp, ["cmp", self(), at("ten")], { output: at("self") });
    expect([got.code, got.out]).toEqual([1, `${at("self")} ${at("ten")} differ: byte 1, line 1\n`]);
  });

  // Children, under a limit on file size and a time limit: a loop that came
  // back would be stopped at once, not fill the disk.
  describe.skipIf(!posix)("the real programs", () => {
    const fed = (line: string, tool: string) => {
      fs.writeFileSync(at("s"), "abc\n");
      fs.writeFileSync(at("a"), "xyz\n");
      const got = shell(`ulimit -f 64; ${line}`, tool);
      return { code: got.code, err: got.err, s: fs.readFileSync(at("s"), "utf-8") };
    };

    it.each([
      ['"$@" s >> s', "s", "abc\n"],
      ['"$@" < s >> s', "-", "abc\n"],
      ['"$@" - s < a >> s', "s", "abc\nxyz\n"],
      ['"$@" -n s >> s', "s", "abc\n"],
      ['"$@" a s > s', "s", "xyz\n"],
    ])("cat: %s", (line, name, s) => {
      expect(fed(line, "cat")).toEqual({ code: 1, err: `cat: ${name}: input file is output file\n`, s });
    }, 40_000);

    it.each([
      // Opening the output empties it first, as GNU tee does.
      ['"$@" s < s', ""],
      // GNU copies these for ever. Here what was there is copied once.
      ['"$@" -a s < s > /dev/null', "abc\nabc\n"],
      ['"$@" < s >> s', "abc\nabc\n"],
      ['"$@" -a s < s', "abc\nabc\n"],
    ])("tee: %s", (line, s) => {
      expect(fed(line, "tee")).toEqual({ code: 0, err: "", s });
    }, 40_000);

    it("grep: a s >> s", () => {
      expect(fed('"$@" a s >> s', "grep")).toEqual({
        code: 2,
        err: "grep: s: input file is also the output\n",
        s: "abc\n",
      });
    }, 40_000);

    // `s` grows while it is read, and /dev/zero would never end it.
    it("cmp: -l s /dev/zero >> s reads s only as far as it went", () => {
      const got = fed('"$@" -l s /dev/zero >> s', "cmp");
      expect([got.code, got.err]).toEqual([1, "cmp: EOF on s after byte 4, line 2\n"]);
      expect(got.s.split("\n")).toHaveLength(6);
    }, 40_000);

    // These read all of an input before they write anything of it.
    it.each([
      ["md5sum", '"$@" s s >> s'],
      ["sha256sum", '"$@" s >> s'],
      ["head", '"$@" -n 100 s >> s'],
    ])("%s ends by itself: %s", (tool, line) => {
      expect(fed(line, tool)).toMatchObject({ code: 0, err: "" });
    }, 40_000);
  });
});

describe("env -C with no command", () => {
  it("refuses, as GNU does", () => {
    expect(invoke(env, ["env", "-C", "/"])).toEqual({
      code: 125,
      out: "",
      err: "env: must specify command with --chdir (-C)\n",
    });
  });
});

describe("a bare name is looked up on PATH only", () => {
  const found = (env: Record<string, string>, platform: string, there: string[]) =>
    findOnPath("df", env, platform, (file) => there.includes(file));

  it.each([
    ["win32", { Path: ";.;bin;\\tools;C:\\bin" }, ["C:\\bin\\df.exe"], "C:\\bin\\df.exe"],
    ["win32", { PATH: "C:\\a\\" }, ["C:\\a\\df.com"], "C:\\a\\df.com"],
    ["win32", { PATH: "\\\\host\\share" }, ["\\\\host\\share\\df.exe"], "\\\\host\\share\\df.exe"],
    ["linux", { PATH: ":.:bin:/usr/bin" }, ["/usr/bin/df"], "/usr/bin/df"],
  ])("%s %o", (platform, env, there, file) => {
    const asked: string[] = [];
    expect(findOnPath("df", env as unknown as Record<string, string>, platform, (f) => (asked.push(f), there.includes(f)))).toBe(file);
    // Nothing relative is ever so much as asked about.
    for (const f of asked) expect(f).toMatch(/^(\/|[A-Z]:\\|\\\\)/);
  });

  it("finds nothing where there is nothing", () => {
    expect([found({}, "linux", ["df"]), found({}, "win32", ["df.exe"]), found({ PATH: "." }, "linux", ["./df"])]).toEqual([
      undefined, undefined, undefined,
    ]);
  });

  // With no PATH, `execvp` searches /bin and /usr/bin; an empty one is a choice.
  it("searches the system's own directories only when PATH is absent", () => {
    const usual = ["/usr/bin/df"];
    expect([found({}, "linux", usual), found({ PATH: undefined as unknown as string }, "linux", usual)]).toEqual([
      "/usr/bin/df", "/usr/bin/df",
    ]);
    expect(found({ PATH: "" }, "linux", usual)).toBeUndefined();
    expect(found({}, "win32", usual)).toBeUndefined();
  });

  it.skipIf(!linux)("df runs with no PATH at all, and not with an empty one", () => {
    const run = (PATH: string | undefined) => {
      const got = spawnReal(process.execPath, ["--import", TSX, script("df"), "/"], {
        cwd: dir,
        env: { PATH },
        encoding: "utf-8",
        timeout: 30_000,
      });
      return { code: got.status, err: got.stderr };
    };
    expect(run(undefined)).toEqual({ code: 0, err: "" });
    expect(run("").code).not.toBe(0);
  }, 70_000);

  it.skipIf(!posix)("asks the real file system by default: a program, not a directory", () => {
    fs.mkdirSync(at("bin/df"), { recursive: true });
    fs.writeFileSync(at("bin/plain"), "");
    fs.writeFileSync(at("bin/tool"), "", { mode: 0o755 });
    const env = { PATH: at("bin") };
    expect(["df", "plain", "tool", "none"].map((n) => findOnPath(n, env, "linux"))).toEqual([
      undefined, undefined, at("bin/tool"), undefined,
    ]);
  });

  it("df starts what was found", () => {
    const started: string[] = [];
    const systemDf = systemDfFrom(
      (file) => (started.push(file), "Filesystem 1024-blocks Used Available Capacity Mounted on\n/d 1 1 0 100% /\n"),
      () => findOnPath("df", { Path: ".;C:\\bin" }, "win32", (f) => f === "C:\\bin\\df.exe"),
    );
    invoke((host) => df(host, systemDf), ["df"]);
    expect(started).toEqual(["C:\\bin\\df.exe"]);
  });

  it.skipIf(!linux)("df, with nothing injected, starts the one on the host's PATH", () => {
    fs.mkdirSync(at("dfbin"));
    const table = "Filesystem 1024-blocks Used Available Capacity Mounted on\\n/dev/fake 1 1 0 100%% /fake\\n";
    fs.writeFileSync(at("dfbin/df"), `#!/bin/sh\nprintf '${table}'\n`, { mode: 0o755 });
    const got = invoke((host) => df(Object.assign(host, { env: { PATH: at("dfbin") } })), ["df"]);
    expect(got.out).toContain("/dev/fake");
  });

  it("xargs starts the echo it found, or stands in for one", () => {
    const asked: string[] = [];
    const run = (find: (name: string) => string | undefined) =>
      executeCommand(["echo", "hi"], { verbose: false, inheritOutput: false, environment: {}, warn: () => {}, find });
    expect(run((name) => (asked.push(name), undefined)).stdout).toBe("hi\n");
    expect(run(() => at("no-echo-here")).stdout).toBe("hi\n");
    if (posix) expect(run(() => "/bin/echo").stdout).toBe("hi\n");
    expect(asked).toEqual(["echo"]);
  });
});

describe("a write that fails", () => {
  const sink = (fail: NodeJS.ErrnoException[], most = 2) => {
    let got = "";
    const failures: string[] = [];
    const write = descriptorWriter(1, (e) => failures.push(e.code!), (_, bytes, from) => {
      const err = fail.shift();
      if (err) throw err;
      const piece = bytes.subarray(from, from + most);
      got += String(Buffer.from(piece));
      return piece.length;
    });
    return { write, got: () => got, failures };
  };

  it("writes all of a chunk, waiting on a full pipe", () => {
    const s = sink([errno("EAGAIN")]);
    expect([s.write("hello"), s.write(Buffer.from("!"))]).toEqual([true, true]);
    expect(s.got()).toBe("hello!");
  });

  it("tells the first failure once, and takes no more", () => {
    const s = sink([errno("ENOSPC"), errno("EIO")]);
    expect([s.write("a"), s.write("b")]).toEqual([false, false]);
    expect(s.failures).toEqual(["ENOSPC"]);
  });

  it("says nothing of a closed pipe", () => {
    expect(writeErrorLine("t", errno("EPIPE"))).toBeNull();
    expect(writeErrorLine("t", errno("ENOSPC"))).toBe("t: write error: No space left on device\n");
  });

  const url = import.meta.url;
  const self = fileURLToPath(url);

  /** A stand-in process whose streams can fail later, as Node's do. */
  const fake = (fd?: number) => {
    const listeners: Record<string, (err: NodeJS.ErrnoException) => void> = {};
    const written: string[] = [];
    const stream = (name: string) => ({
      write: (text: string) => void written.push(`${name}:${text}`),
      on: (_: string, listener: (err: NodeJS.ErrnoException) => void) => void (listeners[name] = listener),
      once: () => {},
    });
    const host = {
      argv: ["node", self],
      platform: process.platform,
      env: {},
      cwd: () => dir,
      stdout: { ...stream("out"), fd },
      stderr: stream("err"),
      stdin: {},
      exitCode: undefined as number | string | undefined,
      umask: () => 0o22,
      on: () => {},
      exit: (status?: number): never => {
        host.exitCode = status;
        throw new Exited();
      },
    };
    return { host, asTool: host as unknown as HostProcess, asProgram: host as unknown as Process, written, listeners };
  };

  it.each([
    ["ENOSPC", 1, ["err:bounded.test: write error: No space left on device\n"]],
    ["EPIPE", BROKEN_PIPE, []],
  ])("later, with %s, on standard output: status %s", (code, status, said) => {
    for (const start of [
      (f: ReturnType<typeof fake>) => runAsTool(url, () => {}, f.asTool),
      (f: ReturnType<typeof fake>) => runAsProgram(url, () => {}, f.asProgram),
    ]) {
      const f = fake();
      start(f);
      f.listeners.out(errno(code));
      f.listeners.out(errno(code));
      expect([f.host.exitCode, f.written]).toEqual([status, said]);
    }
  });

  it.each([
    ["EIO", undefined, 1],
    ["EPIPE", undefined, BROKEN_PIPE],
    ["EPIPE", 2, 2],
  ])("on standard error, %s after status %s leaves %s", (code, before, after) => {
    const f = fake();
    runAsTool(url, () => {}, f.asTool);
    f.host.exitCode = before;
    f.listeners.err(errno(code));
    expect([f.host.exitCode, f.written]).toEqual([after, []]);
  });

  describe("at once, to a descriptor", () => {
    it("writes straight to it", () => {
      const fd = fs.openSync(at("direct"), "w");
      const f = fake(fd);
      runAsTool(url, (host) => {
        host.stdout.on("error", () => {});
        host.stdout.once("drain", () => {});
        expect(host.stdout.write("straight")).toBe(true);
      }, f.asTool);
      fs.closeSync(fd);
      expect([fs.readFileSync(at("direct"), "utf-8"), f.written]).toEqual(["straight", []]);
    });

    it.skipIf(!linux).each([
      [(h: ToolHost) => void (h.exitCode = 0)],
      [(h: ToolHost) => h.exit(0)],
      [(h: ToolHost) => h.exit()],
    ])("a full disk keeps status 1 whatever the tool says after", (after) => {
      const fd = fs.openSync("/dev/full", "w");
      const f = fake(fd);
      const run = () =>
        runAsTool(url, (host) => {
          expect(host.stdout.write("x")).toBe(false);
          after(host);
        }, f.asTool);
      try {
        run();
      } catch (e) {
        expect(e).toBeInstanceOf(Exited);
      }
      fs.closeSync(fd);
      expect([f.host.exitCode, f.written]).toEqual([1, ["err:bounded.test: write error: No space left on device\n"]]);
    });

    it.skipIf(!linux)("a reader that has gone ends the tool, with 141 and no word", () => {
      spawnReal("mkfifo", [at("fifo")], { cwd: dir });
      const reader = fs.openSync(at("fifo"), fs.constants.O_RDONLY | fs.constants.O_NONBLOCK);
      const writer = fs.openSync(at("fifo"), "w");
      fs.closeSync(reader);
      const f = fake(writer);
      expect(() => runAsTool(url, (host) => host.stdout.write("x"), f.asTool)).toThrow(Exited);
      fs.closeSync(writer);
      expect([f.host.exitCode, f.written]).toEqual([BROKEN_PIPE, []]);
    });
  });
});

describe("the host built over a process", () => {
  it("tells one open file from another", () => {
    const host = createToolHost({} as unknown as HostProcess);
    const fd = fs.openSync(at("ten"), "r");
    expect(host.identify!(fd)).toMatchObject({ regular: true, size: 10n });
    fs.closeSync(fd);
    expect(host.identify!(1 << 20)).toBeNull();
  });

  it("records the status a tool sets", () => {
    const process_ = { exitCode: 0 } as unknown as HostProcess;
    createToolHost(process_).exitCode = 3;
    expect(process_.exitCode).toBe(3);
  });

  it("opens standard input under its own caps", () => {
    const process_ = { argv: [], limits: { maxInput: 3 } } as unknown as HostProcess;
    const host = createToolHost(process_);
    expect(host.limits).toEqual({ maxInput: 3 });
    const stream = host.openStdin!(0);
    stream.close();
    expect(String(host.readFile(at("ten")))).toBe("123456789\n");
    if (linux) expect(() => host.readFile("/dev/zero")).toThrow(TooLarge);
  });
});

describe.skipIf(!linux)("the real programs", () => {
  it.each([
    ["grep", ["x", "/dev/zero"]],
    ["sort", ["/dev/zero"]],
    ["join", ["/dev/zero", "/dev/null"]],
    ["cmp", ["/dev/zero", "/dev/zero"]],
    ["md5sum", ["/dev/zero"]],
  ])("%s refuses /dev/zero under the real cap", (tool, words) => {
    expect(real(tool, ...words)).toEqual({ code: 2, out: "", err: `${tool}: /dev/zero: input too large\n` });
  }, 60_000);

  it("caps standard input too", () => {
    expect(shell('"$@" < /dev/zero', "sort")).toEqual({ code: 2, out: "", err: "sort: -: input too large\n" });
  }, 60_000);

  it.each([
    ["grep", "y fifo"],
    ["head", "-n 1 fifo"],
    ["cat", "fifo"],
  ])("%s answers from a pipe that never ends", (tool, words) => {
    const line = `rm -f fifo; mkfifo fifo; yes > fifo 2>/dev/null & "$@" ${words} | head -n 1`;
    expect(shell(line, tool)).toMatchObject({ out: "y\n", err: "" });
  }, 40_000);

  it("head stops reading standard input once it has enough", () => {
    expect(shell('set -o pipefail; yes | "$@" -n 2', "head")).toMatchObject({ out: "y\ny\n", err: "" });
  }, 40_000);

  it.each(["yes", "cat"])("%s leaves quietly, with 141, when the reader closes", (tool) => {
    const words = tool === "cat" ? "/dev/zero" : "";
    const got = shell(`"$@" ${words} | head -c 1 >/dev/null; exit \${PIPESTATUS[0]}`, tool);
    expect(got).toEqual({ code: 141, out: "", err: "" });
  }, 40_000);

  it.each([
    ["cat", "ten"],
    ["yes", ""],
    ["seq", "100000"],
    ["grep", "1 ten"],
    ["rm", "-v doomed"],
    ["cp", "-v ten copied"],
  ])("%s says it cannot write to a full disk", (tool, words) => {
    fs.writeFileSync(at("doomed"), "");
    expect(shell(`"$@" ${words} > /dev/full`, tool)).toEqual({
      code: 1,
      out: "",
      err: `${tool}: write error: No space left on device\n`,
    });
    // The work is still done, as GNU does it.
    if (tool === "rm") expect(fs.existsSync(at("doomed"))).toBe(false);
  }, 40_000);
});
