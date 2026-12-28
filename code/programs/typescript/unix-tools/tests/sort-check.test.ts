/**
 * sort-check.test.ts -- `sort -c`, `-C`, `-m`, `-k`, the atomic `-o`, the
 * exit statuses and raw bytes (#23999).
 *
 *     status   meaning
 *     ------   -------------------------------------------------------
 *       0      done; with -c or -C, the input is in order
 *       1      -c or -C found a line out of order, and nothing else
 *       2      trouble: bad command line, unreadable input, bad output
 *
 * The first half runs the real program on real files. The second runs
 * `runSort` in-process on fakes, and the third makes the atomic writer fail
 * by handing it file operations that throw.
 */

import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { createSortFiles, nodeSortOps } from "../src/node-io.js";
import { runSort, type SortFiles } from "../src/sort.js";
import type { ToolHost } from "../src/tool-io.js";

const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;
const SORT = fileURLToPath(new URL("../src/sort.ts", import.meta.url));

let tmp: string;
beforeEach(() => {
  tmp = fs.mkdtempSync(path.join(os.tmpdir(), "sort-check-"));
});
afterEach(() => {
  fs.rmSync(tmp, { recursive: true, force: true });
});

const at = (name: string) => path.join(tmp, name);
/** Contents as latin1, so that every byte is one visible character. */
const put = (name: string, text: string) => fs.writeFileSync(at(name), text, "latin1");
const get = (name: string) => fs.readFileSync(at(name), "latin1");

/** Start the real `sort` in `tmp`. */
function start(args: string[], input = "") {
  const child = spawnSync(process.execPath, ["--import", TSX, SORT, ...args], {
    cwd: tmp,
    input: Buffer.from(input, "latin1"),
    timeout: 30_000,
  });
  return {
    status: child.status,
    out: child.stdout.toString("latin1"),
    err: child.stderr.toString("utf-8"),
  };
}

describe("the real program", { timeout: 60_000 }, () => {
  it("-c reports the first disorder and exits 1; sorted input exits 0", () => {
    put("f", "a\nc\nb\n");
    expect(start(["-c", "f"])).toEqual({ status: 1, out: "", err: "sort: f:3: disorder: b\n" });
    expect(start(["-c"], "a\nb\n")).toEqual({ status: 0, out: "", err: "" });
  });

  it("-C says nothing", () => {
    expect(start(["-C"], "b\na\n")).toEqual({ status: 1, out: "", err: "" });
  });

  it("-c -o is a usage error, and FILE is not rewritten", () => {
    put("f", "b\na\n");
    expect(start(["-c", "-o", "f", "f"])).toMatchObject({ status: 2, out: "" });
    expect(get("f")).toBe("b\na\n");
  });

  it("-m merges and does not sort", () => {
    put("x", "b\na\n");
    put("y", "c\n");
    expect(start(["-m", "x", "y"])).toMatchObject({ status: 0, out: "b\na\nc\n" });
  });

  it("-o replaces the file with a new one, keeping its mode", () => {
    put("f", "b\na\n");
    fs.chmodSync(at("f"), 0o640);
    const before = fs.statSync(at("f"));
    expect(start(["-o", "f", "f"])).toMatchObject({ status: 0 });
    const after = fs.statSync(at("f"));
    expect(get("f")).toBe("a\nb\n");
    expect(after.ino).not.toBe(before.ino);
    expect(after.mode & 0o7777).toBe(0o640);
    expect(fs.readdirSync(tmp)).toEqual(["f"]);
  });

  it("-o writes through a symbolic link, and into a device", () => {
    put("real", "b\na\n");
    fs.symlinkSync("real", at("link"));
    expect(start(["-o", "link", "link"])).toMatchObject({ status: 0 });
    expect(fs.lstatSync(at("link")).isSymbolicLink()).toBe(true);
    expect(get("real")).toBe("a\nb\n");
    expect(start(["-o", "/dev/null", "real"])).toEqual({ status: 0, out: "", err: "" });
    // A shell pipe: Node's own are sockets, which cannot be opened by name.
    const piped = spawnSync(
      "sh",
      ["-c", '"$0" --import "$1" "$2" -o /dev/stdout real | cat', process.execPath, TSX, SORT],
      { cwd: tmp, encoding: "utf-8", timeout: 30_000 },
    );
    expect(piped).toMatchObject({ status: 0, stdout: "a\nb\n", stderr: "" });
  });

  it("trouble exits 2", () => {
    expect(start(["missing"]).status).toBe(2);
    expect(start(["--no-such-flag"]).status).toBe(2);
    expect(start(["-o", "no/such/dir"], "a\n").status).toBe(2);
  });

  it("keeps bytes that are not UTF-8, and orders by byte", () => {
    put("f", "\xff\x01\n\xe9\nz\n\x80\n");
    expect(start(["-o", "f", "f"])).toMatchObject({ status: 0, err: "" });
    expect(get("f")).toBe("z\n\x80\n\xe9\n\xff\x01\n");
    expect(start(["f"]).out).toBe("z\n\x80\n\xe9\n\xff\x01\n");
  });
});

// ---------------------------------------------------------------------------
// In-process.
// ---------------------------------------------------------------------------

/** Run `sort ARGS` on fakes. Text is latin1: one character per byte. */
function sort(args: string[], stdin = "", files: Record<string, string> = {}) {
  const writes: Array<[string, string]> = [];
  let out = "";
  let err = "";
  let status: number | undefined;
  const fake: SortFiles = {
    read: (file) => {
      if (files[file] === undefined) throw new Error(`ENOENT: ${file}`);
      return Buffer.from(files[file], "latin1");
    },
    replaceAtomically: (file, data) => {
      writes.push([file, Buffer.from(data).toString("latin1")]);
    },
  };
  const unused = () => {
    throw new Error("sort does not use this");
  };
  class Exited extends Error {}
  const host: ToolHost = {
    argv: ["node", "sort", ...args],
    platform: "linux",
    env: {},
    cwd: unused,
    stdout: {
      write: (chunk) => ((out += Buffer.from(chunk as Uint8Array).toString("latin1")), true),
      on: unused,
      once: unused,
    },
    stderr: { write: (chunk) => void (err += String(chunk)) },
    stdin: {},
    readStdin: () => Buffer.from(stdin, "latin1"),
    readDevStdin: unused,
    on: unused,
    after: unused,
    every: unused,
    exit: (code) => {
      status = code ?? 0;
      throw new Exited();
    },
  };
  try {
    runSort(host, fake);
  } catch (thrown) {
    if (!(thrown instanceof Exited)) throw thrown;
  }
  return { code: status ?? Number(host.exitCode ?? 0), out, err, writes };
}

/** `[flags, input, the number of the first line out of order or 0]`. */
const CHECKS: Array<[string[], string, number]> = [
  [[], "", 0],
  [[], "a\n", 0],
  [[], "a\na\nb\n", 0],
  [[], "b\na\n", 2],
  [["-r"], "b\na\n", 0],
  [["-r"], "a\nb\n", 2],
  [["-n"], "9\n10\n", 0],
  [["-n"], "10\n9\n", 2],
  // Equal as numbers, so the whole lines decide, unless -s says not to.
  [["-n"], "1b\n1a\n", 2],
  [["-n", "-s"], "1b\n1a\n", 0],
  [["-n", "-r"], "1a\n1b\n", 2],
  // -u asks for strictly increasing lines.
  [["-u"], "a\na\n", 2],
  [["-u", "-f"], "a\nA\n", 2],
  [["-u", "-n"], "1a\n1b\n", 2],
  [["-f"], "a\nB\n", 0],
  [["-f"], "B\na\n", 2],
  [["-b"], "  a\nb\n", 0],
  [["-d"], "a-c\nab\n", 2],
  [["-M"], "JAN\nFEB\n", 0],
  [["-M"], "FEB\nJAN\n", 2],
  [["-V"], "v2\nv10\n", 0],
  [["-h"], "1K\n2\n", 2],
  [["-k", "2"], "b 1\na 2\n", 0],
  [["-k", "2"], "a 2\nb 1\n", 2],
  [["-k2,2n"], "x 9\ny 10\n", 0],
  [["-k", "2n"], "x 10\ny 9\n", 2],
  [["-k2nr"], "x 10\ny 9\n", 0],
  [["-t", ":", "-k", "2,2"], "b:1\na:2\n", 0],
  [["-t:", "-k2,2"], "a:2\nb:1\n", 2],
  // Characters within a field. The blank before a field belongs to it.
  [["-k1.2,1.2"], "ba\nab\n", 0],
  [["-k2b,2"], "x a\ny   b\n", 0],
  [["-k1,1", "-k2n"], "a 2\na 10\nb 1\n", 0],
  [["-z"], "a\0b\0", 0],
  [["-z"], "b\0a\0", 2],
];

describe("sort -c", () => {
  it.each(CHECKS)("%j on %j", (flags, input, line) => {
    const got = sort(["-c", ...flags], input);
    expect(got).toMatchObject({ code: line ? 1 : 0, out: "", writes: [] });
    expect(got.err.startsWith(line ? `sort: -:${line}: disorder: ` : "")).toBe(true);
    expect(got.err === "").toBe(line === 0);
  });

  it.each(CHECKS)("-C %j on %j is the same, silently", (flags, input, line) => {
    expect(sort(["-C", ...flags], input)).toEqual({ code: line ? 1 : 0, out: "", err: "", writes: [] });
  });

  // What sort writes, its own check accepts.
  it.each(CHECKS)("accepts the output of sort %j on %j", (flags, input) => {
    const sorted = sort(flags, input);
    expect(sorted.code).toBe(0);
    expect(sort(["-c", ...flags], sorted.out)).toMatchObject({ code: 0, err: "" });
  });

  it("escapes the line, and the name", () => {
    const got = sort(["-c", "a\x07"], "", { "a\x07": "z\n\x1b[2J\x9b\xff\n" });
    expect(got.err).toBe("sort: a\\x07:2: disorder: \\x1b[2J\\x9b\\xff\n");
  });

  it("shows a UTF-8 line as text", () => {
    const got = sort(["-c"], Buffer.from("z\né\n").toString("latin1").replace("z", "\xff"));
    expect(got.err).toBe("sort: -:2: disorder: é\n");
  });

  it.each<[string[], RegExp]>([
    [["-c", "-o", "f", "f"], /'-co' are incompatible/],
    [["-C", "-o", "f", "f"], /'-Co' are incompatible/],
    [["-c", "-o", "", "f"], /"output" must be a non-empty string/],
    [["-c", "-C", "f"], /'-cC' are incompatible/],
    [["-c", "f", "g"], /extra operand 'g' not allowed with -c/],
    [["-C", "f", "g"], /extra operand 'g' not allowed with -C/],
  ])("%j is a usage error", (args, message) => {
    const got = sort(args, "", { f: "a\n", g: "b\n" });
    expect(got).toMatchObject({ code: 2, out: "", writes: [] });
    expect(got.err).toMatch(message);
  });

  it("an unreadable file is trouble, not disorder", () => {
    expect(sort(["-C", "no"])).toMatchObject({ code: 2, err: "sort: no: ENOENT: no\n" });
  });
});

describe("sort -m", () => {
  const files = { x: "a\nc\ne\n", y: "b\nc\nd", e: "" };

  it("merges sorted files", () => {
    expect(sort(["-m", "x", "e", "y"], "", files).out).toBe("a\nb\nc\nc\nd\ne\n");
    expect(sort(["-m", "-u", "x", "y"], "", files).out).toBe("a\nb\nc\nd\ne\n");
    expect(sort(["-m", "-", "x"], "b\n", files).out).toBe("a\nb\nc\ne\n");
    expect(sort(["-m", "e"], "", files).out).toBe("");
  });

  it("keeps the order of equal lines by file, with -s", () => {
    const tied = { x: "1x\n", y: "1a\n", z: "1m\n" };
    expect(sort(["-m", "-n", "-s", "x", "y", "z"], "", tied).out).toBe("1x\n1a\n1m\n");
    expect(sort(["-m", "-n", "x", "y", "z"], "", tied).out).toBe("1a\n1m\n1x\n");
  });

  it("merges many files", () => {
    const names = Array.from({ length: 9 }, (_, i) => `f${i}`);
    const many = Object.fromEntries(names.map((n, i) => [n, `${(i * 4) % 9}\n${9 + i}\n`]));
    const want = sort(names, "", many).out;
    expect(sort(["-m", "-n", ...names], "", many).out).toBe(sort(["-n", ...names], "", many).out);
    expect(want).not.toBe("");
  });

  it("can write over one of its inputs, and not when one fails", () => {
    expect(sort(["-m", "-o", "x", "x", "y"], "", files).writes).toEqual([["x", "a\nb\nc\nc\nd\ne\n"]]);
    expect(sort(["-m", "-o", "x", "x", "no"], "", files)).toMatchObject({ code: 2, writes: [] });
  });
});

describe("sort with a bad key or separator", () => {
  it.each<[string[], RegExp]>([
    [["-k", "0"], /field number is zero/],
    [["-k", "1.0"], /character offset is zero/],
    [["-k", "x"], /invalid field specification 'x'/],
    [["-k", "1,"], /invalid field specification/],
    [["-k", "1q"], /invalid field specification/],
    [["-t", "", "-k1"], /"field_separator" must be a non-empty string/],
    [["-t", "ab", "-k1"], /multi-character tab/],
    [["-t", "é", "-k1"], /multi-character tab/],
  ])("%j exits 2", (args, message) => {
    const got = sort(args, "a\n");
    expect(got).toMatchObject({ code: 2, out: "" });
    expect(got.err).toMatch(message);
  });

  it("\\0 as the separator is NUL", () => {
    expect(sort(["-t", "\\0", "-k2"], "a\0z\nb\0y\n").out).toBe("b\0y\na\0z\n");
  });
});

describe("sort and raw bytes", () => {
  // In the C locale only ASCII letters fold, and only space and tab are blank.
  it("leaves the case and blankness of high bytes alone", () => {
    expect(sort(["-f"], "\xe9\n\xc9\n\xff\nb\nA\n\xdf\n").out).toBe("A\nb\n\xc9\n\xdf\n\xe9\n\xff\n");
    expect(sort(["-b"], "\xa0a\nb\n").out).toBe("b\n\xa0a\n");
    expect(sort(["-n"], "\xa05\n1\n").out).toBe("\xa05\n1\n");
  });
});

// ---------------------------------------------------------------------------
// The atomic writer, made to fail.
// ---------------------------------------------------------------------------

describe("replaceAtomically", () => {
  const failing = (call: string) => () => {
    throw new Error(`${call} failed`);
  };

  it.each(["writeFileSync", "fchmodSync", "fsyncSync", "renameSync", "closeSync"] as const)(
    "leaves the target alone and no temporary file when %s fails",
    (call) => {
      put("f", "old\n");
      // A failed close must still close, or the descriptor leaks in the test.
      const broken =
        call === "closeSync"
          ? (fd: number) => {
              nodeSortOps.closeSync(fd);
              failing(call)();
            }
          : failing(call);
      const files = createSortFiles({ ...nodeSortOps, [call]: broken });
      expect(() => files.replaceAtomically(at("f"), Buffer.from("new\n"))).toThrow(`${call} failed`);
      expect(get("f")).toBe("old\n");
      expect(fs.readdirSync(tmp)).toEqual(["f"]);
    },
  );

  it("does not follow a symbolic link planted under the temporary name", () => {
    put("f", "old\n");
    put("victim", "precious\n");
    fs.symlinkSync("victim", at(".sort-guess.tmp"));
    const files = createSortFiles({ ...nodeSortOps, randomName: () => "guess" });
    expect(() => files.replaceAtomically(at("f"), Buffer.from("new\n"))).toThrow(/EEXIST/);
    expect(get("victim")).toBe("precious\n");
    expect(get("f")).toBe("old\n");
    // It is not ours, so it is not removed.
    expect(fs.existsSync(at(".sort-guess.tmp"))).toBe(true);
  });

  it("creates a missing file with the default mode, also through a dangling link", () => {
    put("plain", "");
    fs.symlinkSync("made", at("link"));
    createSortFiles().replaceAtomically(at("link"), Buffer.from("new\n"));
    expect(get("made")).toBe("new\n");
    expect(fs.statSync(at("made")).mode).toBe(fs.statSync(at("plain")).mode);
  });

  it("gives up on a loop of links", () => {
    fs.symlinkSync("loop", at("loop"));
    expect(() => createSortFiles().replaceAtomically(at("loop"), Buffer.from("x"))).toThrow(/ELOOP/);
  });

  it("refuses a file that may not be written, as writing in place would", () => {
    put("f", "old\n");
    const files = createSortFiles({ ...nodeSortOps, accessSync: failing("access") });
    expect(() => files.replaceAtomically(at("f"), Buffer.from("new\n"))).toThrow("access failed");
    expect(get("f")).toBe("old\n");
  });

  // Only the owner or root may give a file away. What the new file cannot
  // keep must not widen who can use it.
  it.each([
    [0o6775, "gid", 0o755],
    [0o664, "gid", 0o644],
  ])("narrows mode %o when the %s cannot be kept", (mode, _, expected) => {
    put("f", "old\n");
    fs.chmodSync(at("f"), mode);
    const files = createSortFiles({
      ...nodeSortOps,
      lstatSync: (file) => {
        const stats = nodeSortOps.lstatSync(file);
        return Object.assign(stats, { gid: stats.gid + 1 });
      },
      fchownSync: failing("fchown"),
    });
    files.replaceAtomically(at("f"), Buffer.from("new\n"));
    expect(fs.statSync(at("f")).mode & 0o7777).toBe(expected);
  });
});

// ---------------------------------------------------------------------------
// The security review's findings. sort never resolves a symbolic link itself.
// ---------------------------------------------------------------------------

/**
 *     work/l -> ../real/sub        `work/l/../data` is `real/data`, because
 *     work/data                    the kernel follows `l` before it applies
 *     real/data                    the `..`; the text alone says `work/data`
 */
function dotDotLayout(): void {
  fs.mkdirSync(at("work"));
  fs.mkdirSync(at("real/sub"), { recursive: true });
  fs.symlinkSync("../real/sub", at("work/l"));
  put("real/data", "b\na\n");
  put("work/data", "bystander\n");
}

describe("-o resolves names as the kernel does", { timeout: 60_000 }, () => {
  it("the real program: l/../data changes the file it names, and no other", () => {
    dotDotLayout();
    expect(start(["-o", "work/l/../data", "work/l/../data"])).toMatchObject({ status: 0, err: "" });
    expect(get("real/data")).toBe("a\nb\n");
    expect(get("work/data")).toBe("bystander\n");
    expect(fs.readdirSync(at("real")).sort()).toEqual(["data", "sub"]);
  });

  it("the writer: the same, for a new file too", () => {
    dotDotLayout();
    // Not `path.join`, which would collapse the `..` in the test itself.
    createSortFiles().replaceAtomically(`${tmp}/work/l/../new`, Buffer.from("n\n"));
    expect(get("real/new")).toBe("n\n");
    expect(fs.existsSync(at("work/new"))).toBe(false);
  });

  /** The ops, noting every name that was opened or renamed onto. */
  function watched() {
    const opened: Array<[string, string | number]> = [];
    const renamed: string[] = [];
    const files = createSortFiles({
      ...nodeSortOps,
      openSync: (file, flags, mode) => {
        opened.push([file, flags]);
        return nodeSortOps.openSync(file, flags, mode);
      },
      renameSync: (from, to) => {
        renamed.push(to);
        nodeSortOps.renameSync(from, to);
      },
    });
    return { files, opened, renamed };
  }
  const inPlace = fs.constants.O_WRONLY | fs.constants.O_CREAT | fs.constants.O_TRUNC;

  // Opening the name the user gave leaves `fs.protected_symlinks` and the
  // permission checks to the kernel.
  it("a symbolic link is opened by its own name", () => {
    put("real", "old\n");
    fs.symlinkSync("real", at("link"));
    const { files, opened, renamed } = watched();
    files.replaceAtomically(at("link"), Buffer.from("new\n"));
    expect(opened).toEqual([[at("link"), inPlace]]);
    expect(renamed).toEqual([]);
    expect(fs.lstatSync(at("link")).isSymbolicLink()).toBe(true);
    expect(get("real")).toBe("new\n");
  });

  it("a hard-linked file is written in place, so both names agree", () => {
    put("f", "old, and longer\n");
    fs.linkSync(at("f"), at("g"));
    const { files, opened, renamed } = watched();
    files.replaceAtomically(at("f"), Buffer.from("new\n"));
    expect(opened).toEqual([[at("f"), inPlace]]);
    expect(renamed).toEqual([]);
    expect(get("g")).toBe("new\n");
  });

  it("a name that cannot be examined is left to open to judge", () => {
    put("f", "old\n");
    const files = createSortFiles({
      ...nodeSortOps,
      lstatSync: () => {
        throw Object.assign(new Error("EACCES"), { code: "EACCES" });
      },
    });
    files.replaceAtomically(at("f"), Buffer.from("new\n"));
    expect(get("f")).toBe("new\n");
  });
});

/** Ops that run `change` just after the target is first examined. */
function racing(target: string, change: () => void) {
  let changed = false;
  return createSortFiles({
    ...nodeSortOps,
    lstatSync: (file) => {
      try {
        return nodeSortOps.lstatSync(file);
      } finally {
        if (file === target && !changed) {
          changed = true;
          change();
        }
      }
    },
  });
}

describe("a target that changes while it is being replaced", () => {
  it("swapped for a link to a set-id file: abort, and copy nothing from it", () => {
    put("f", "old\n");
    put("victim", "precious\n");
    fs.chmodSync(at("victim"), 0o4755);
    const files = racing(at("f"), () => {
      fs.unlinkSync(at("f"));
      fs.symlinkSync("victim", at("f"));
    });
    expect(() => files.replaceAtomically(at("f"), Buffer.from("evil\n"))).toThrow(/changed/);
    expect(fs.lstatSync(at("f")).isSymbolicLink()).toBe(true);
    expect(get("victim")).toBe("precious\n");
    expect(fs.readdirSync(tmp).sort()).toEqual(["f", "victim"]);
  });

  it.each<[string, () => void]>([
    ["another file", () => (put("other", "theirs\n"), fs.renameSync(at("other"), at("f")))],
    ["a second link", () => fs.linkSync(at("f"), at("g"))],
  ])("given %s: abort", (_, change) => {
    put("f", "old\n");
    const files = racing(at("f"), change);
    expect(() => files.replaceAtomically(at("f"), Buffer.from("new\n"))).toThrow(/changed/);
    expect(get("f")).not.toBe("new\n");
    expect(fs.readdirSync(tmp).filter((n) => n.startsWith(".sort-"))).toEqual([]);
  });

  it("created where there was none: abort, and leave it", () => {
    const files = racing(at("f"), () => put("f", "theirs\n"));
    expect(() => files.replaceAtomically(at("f"), Buffer.from("new\n"))).toThrow(/changed/);
    expect(get("f")).toBe("theirs\n");
    expect(fs.readdirSync(tmp)).toEqual(["f"]);
  });
});

describe("-o never copies set-id bits", { timeout: 60_000 }, () => {
  it.each([
    [0o4755, 0o755],
    [0o2775, 0o775],
    [0o6711, 0o711],
    [0o1755, 0o1755],
  ])("the real program: mode %o becomes %o", (mode, expected) => {
    put("f", "b\na\n");
    fs.chmodSync(at("f"), mode);
    expect(start(["-o", "f", "f"])).toMatchObject({ status: 0 });
    expect(fs.statSync(at("f")).mode & 0o7777).toBe(expected);
  });
});

/**
 * A pattern that can start a match at every position, or split a run of digits
 * two ways, takes time in the square of the line: seconds at this length,
 * where a linear one takes a millisecond.
 */
describe("a long line is read in linear time", () => {
  const blanks = " ".repeat(80_000);
  const digits = "1".repeat(80_000);
  it.each(["-h", "-g", "-n"])("%s", (flag) => {
    for (const line of [`1${blanks}x`, `${blanks}x`, `${digits}x`, `.${digits}x`]) {
      const before = performance.now();
      expect(sort(["-c", flag], `${line}\n${line}\n`).err).toBe("");
      expect(performance.now() - before).toBeLessThan(500);
    }
  });
});

// ---------------------------------------------------------------------------
// Another user's file.
// ---------------------------------------------------------------------------

/**
 * Someone creates `/tmp/out` first, and root then runs `sort -o /tmp/out`. A
 * rename would hand them the output, under their own mode. Opening the name
 * lets the kernel apply `fs.protected_regular` and refuse.
 */
describe("-o on a file that another user owns", { timeout: 60_000 }, () => {
  /** Replace `f`, as the user who is `offset` from its owner. */
  function replaceAs(offset: number | null) {
    put("f", "old\n");
    const owner = fs.statSync(at("f")).uid;
    const opened: Array<[string, string | number]> = [];
    const renamed: string[] = [];
    createSortFiles({
      ...nodeSortOps,
      euid: () => (offset === null ? null : owner + offset),
      openSync: (file, flags, mode) => {
        opened.push([file, flags]);
        return nodeSortOps.openSync(file, flags, mode);
      },
      renameSync: (from, to) => {
        renamed.push(to);
        nodeSortOps.renameSync(from, to);
      },
    }).replaceAtomically(at("f"), Buffer.from("new\n"));
    expect(get("f")).toBe("new\n");
    return { opened, renamed };
  }

  it("is opened by its own name, not renamed over", () => {
    const flags = fs.constants.O_WRONLY | fs.constants.O_CREAT | fs.constants.O_TRUNC;
    expect(replaceAs(1)).toEqual({ opened: [[at("f"), flags]], renamed: [] });
  });

  it.each<[string, number | null]>([
    ["our own file", 0],
    ["a system with no user ids", null],
  ])("is not the case for %s: it is replaced atomically", (_, offset) => {
    const { opened, renamed } = replaceAs(offset);
    expect(renamed).toEqual([at("f")]);
    expect(opened).toEqual([[expect.stringContaining("/.sort-"), "wx"]]);
  });

  it("asks the process who it is", () => {
    expect(nodeSortOps.euid()).toBe(process.geteuid?.() ?? null);
  });

  // Only root can make a file that belongs to somebody else.
  it.skipIf(process.geteuid?.() !== 0)("the real program, as root, writes in place", () => {
    put("f", "b\na\n");
    fs.chownSync(at("f"), 65534, 65534);
    const before = fs.statSync(at("f"));
    expect(start(["-o", "f", "f"])).toMatchObject({ status: 0, err: "" });
    expect(fs.statSync(at("f"))).toMatchObject({ ino: before.ino, uid: 65534 });
    expect(get("f")).toBe("a\nb\n");
  });
});
