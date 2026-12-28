/**
 * sort-output.test.ts -- `sort -o FILE` must not destroy FILE (#23996).
 *
 * The danger is that FILE is often one of the inputs (`sort -o data data`),
 * or holds the only good copy of an earlier result. If an input cannot be
 * read and `sort` writes anyway, what was in FILE is replaced by a sort of
 * whatever was left, which may be nothing at all:
 *
 *     inputs all read?   -o FILE                    exit
 *     ----------------   ------------------------   ----
 *     yes                holds the sorted lines        0
 *     no                 not opened, byte-identical    1
 *
 * Most cases run `runSort(host, files)` in-process: the host and the files are
 * fakes held in memory, which also remember every write that was asked for.
 * The last one starts the real program on real files.
 */

import { describe, expect, it } from "vitest";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { runSort, type SortFiles } from "../src/sort.js";
import type { ToolHost } from "../src/tool-io.js";

interface Options {
  /** What standard input holds; `null` means it cannot be read. */
  stdin?: string | null;
  /** The files that exist. Reading any other one fails. */
  files?: Record<string, string>;
  /** Writing fails with this message. */
  cannotWrite?: string;
}

/** Stands for the process ending: thrown by the fake `exit`. */
class Exited extends Error {}

/** Run `sort ARGS` on fakes, and report everything it did. */
function sort(args: string[], options: Options = {}) {
  const contents = new Map(Object.entries(options.files ?? {}));
  const writes: string[] = [];
  let out = "";
  let err = "";
  let status: number | undefined;

  const files: SortFiles = {
    read: (file) => {
      const text = contents.get(file);
      if (text === undefined) throw new Error(`EACCES: permission denied, open '${file}'`);
      return text;
    },
    write: (file, text) => {
      writes.push(file);
      if (options.cannotWrite !== undefined) throw new Error(options.cannotWrite);
      contents.set(file, text);
    },
  };

  const unused = () => {
    throw new Error("sort does not use this");
  };
  const host: ToolHost = {
    argv: ["node", "sort", ...args],
    platform: "linux",
    env: {},
    cwd: unused,
    stdout: { write: (chunk) => ((out += String(chunk)), true), on: unused, once: unused },
    stderr: { write: (chunk) => void (err += String(chunk)) },
    stdin: {},
    readStdin: () => {
      if (options.stdin === null) throw new Error("EISDIR: illegal operation on a directory, read");
      return Buffer.from(options.stdin ?? "");
    },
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
    runSort(host, files);
  } catch (thrown) {
    if (!(thrown instanceof Exited)) throw thrown;
  }
  return { code: status ?? Number(host.exitCode ?? 0), out, err, writes, contents };
}

const KEPT = "z\nkeep me\n";

describe("sort -o with an input that cannot be read", () => {
  it.each<[string, string[]]>([
    ["no operand", ["-o", "f"]],
    ["the operand -", ["-o", "f", "-"]],
    ["a good file beside standard input", ["-o", "f", "f", "-"]],
  ])("leaves FILE alone when standard input fails: %s", (_, args) => {
    const result = sort(args, { stdin: null, files: { f: KEPT } });
    expect(result).toMatchObject({ code: 1, out: "", writes: [] });
    expect(result.contents.get("f")).toBe(KEPT);
    expect(result.err).toMatch(/^sort: -: EISDIR/);
  });

  it.each<[string, string[]]>([
    ["alone", ["-o", "f", "locked"]],
    ["before a good one", ["-o", "f", "locked", "f"]],
    ["after a good one", ["-o", "f", "f", "locked"]],
  ])("leaves FILE alone when a file operand fails: %s", (_, args) => {
    const result = sort(args, { files: { f: KEPT } });
    expect(result).toMatchObject({ code: 1, out: "", writes: [] });
    expect(result.contents.get("f")).toBe(KEPT);
    expect(result.err).toMatch(/^sort: locked: EACCES/);
  });

  it("names every input that failed", () => {
    const result = sort(["-o", "f", "one", "-", "two"], { stdin: null });
    expect(result).toMatchObject({ code: 1, writes: [] });
    expect(result.err).toMatch(/sort: one: [^\n]*\nsort: -: [^\n]*\nsort: two: /);
  });

  // Without -o the same rule holds: half a result must not look like one.
  it("prints nothing on standard output either", () => {
    const result = sort(["f", "locked"], { files: { f: KEPT } });
    expect(result).toMatchObject({ code: 1, out: "", writes: [] });
  });

  it("escapes control characters in the name and the reason", () => {
    const result = sort(["-o", "f", "a\x1b[2J\nb"]);
    expect(result.code).toBe(1);
    expect(result.err).toContain("sort: a\\x1b[2J\\x0ab: EACCES");
    expect(result.err.trimEnd()).not.toMatch(/[\x00-\x1f]/);
  });
});

describe("sort -o when every input is read", () => {
  it("writes the sorted lines, and nothing to standard output", () => {
    const result = sort(["-o", "out", "in"], { files: { in: "c\na\nb\n" } });
    expect(result).toMatchObject({ code: 0, out: "", err: "", writes: ["out"] });
    expect(result.contents.get("out")).toBe("a\nb\nc\n");
  });

  it("sorts a file in place", () => {
    const result = sort(["-o", "f", "f"], { files: { f: "c\na\nb\n" } });
    expect(result).toMatchObject({ code: 0, out: "", err: "", writes: ["f"] });
    expect(result.contents.get("f")).toBe("a\nb\nc\n");
  });

  it("empties FILE when the input really is empty", () => {
    const result = sort(["-o", "f"], { stdin: "", files: { f: KEPT } });
    expect(result).toMatchObject({ code: 0, writes: ["f"] });
    expect(result.contents.get("f")).toBe("");
  });

  it("reports, escaped, an output that cannot be written", () => {
    const result = sort(["-o", "no\x07dir", "in"], {
      files: { in: "a\n" },
      cannotWrite: "ENOENT: no such file or directory, open 'no\x07dir'",
    });
    expect(result).toMatchObject({ code: 1, out: "" });
    expect(result.err).toBe(
      "sort: no\\x07dir: ENOENT: no such file or directory, open 'no\\x07dir'\n",
    );
  });
});

/**
 * The check flags. `-c` is accepted but not implemented, and `-C` is not
 * known at all. Neither is changed here; these pin that neither one can now
 * write where it did not before.
 */
describe("sort -c and -C", () => {
  it("-c without -o writes no file", () => {
    expect(sort(["-c", "f"], { files: { f: KEPT } })).toMatchObject({ code: 0, writes: [] });
  });

  it("-C is refused, and FILE is left alone", () => {
    const result = sort(["-C", "-o", "f", "f"], { files: { f: KEPT } });
    expect(result).toMatchObject({ code: 1, out: "", writes: [] });
  });
});

describe("the real program", () => {
  const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;
  const SORT = fileURLToPath(new URL("../src/sort.ts", import.meta.url));

  it("keeps FILE when an operand cannot be read, and sorts in place", { timeout: 60_000 }, () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "sort-output-"));
    const file = path.join(tmp, "data");
    const start = (...args: string[]) =>
      spawnSync(process.execPath, ["--import", TSX, SORT, ...args], {
        cwd: tmp,
        input: "",
        encoding: "utf-8",
        timeout: 30_000,
      });
    try {
      fs.writeFileSync(file, KEPT);
      // A directory cannot be read as a file, not even by root.
      const failed = start("-o", "data", "data", ".");
      expect(failed).toMatchObject({ status: 1, stdout: "" });
      expect(failed.stderr).toMatch(/^sort: \.: EISDIR/);
      expect(fs.readFileSync(file, "utf-8")).toBe(KEPT);

      expect(start("-o", "data", "data")).toMatchObject({ status: 0, stdout: "", stderr: "" });
      expect(fs.readFileSync(file, "utf-8")).toBe("keep me\nz\n");
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true });
    }
  });
});
