/**
 * run.test.ts -- each file-changing tool as a whole, in-process.
 *
 * `run(argv, io, openFs, exit)` is given a fake terminal, so what it prints
 * and the status it reports can be read straight back. `operands.test.ts`
 * checks the same tools as real processes.
 */

import { afterEach, beforeEach, describe, expect, it } from "vitest";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { run as chmod } from "../src/chmod.js";
import { run as chown } from "../src/chown.js";
import { run as cp } from "../src/cp.js";
import { run as mv } from "../src/mv.js";
import { run as split, type SplitIo } from "../src/split.js";
import { createNodeFs } from "../src/node-safe-fs.js";
import type { Exit, OpenFs } from "../src/tool-io.js";

type Run = (argv: string[], io: SplitIo, openFs: OpenFs, exit: Exit) => void;

const tools: Record<string, Run> = { chmod, chown, cp, mv, split };
const linux = process.platform === "linux";

let tmp: string;
const at = (name: string) => `${tmp}/${name}`;
const write = (name: string, text: string) => fs.writeFileSync(at(name), text);
const read = (name: string) => fs.readFileSync(at(name), "utf-8");
const there = (name: string) => fs.existsSync(at(name));

beforeEach(() => {
  tmp = fs.mkdtempSync(path.join(os.tmpdir(), "run-test-"));
});

afterEach(() => {
  fs.rmSync(tmp, { recursive: true, force: true });
});

/** Run `tool args...`; `stdin` is what standard input holds. */
function invoke(
  tool: string,
  args: string[],
  { openFs = () => createNodeFs(process.platform), stdin = "" }: { openFs?: OpenFs; stdin?: string } = {},
) {
  let out = "";
  let err = "";
  const statuses: number[] = [];
  const io: SplitIo = {
    stdout: (text) => void (out += text),
    stderr: (text) => void (err += text),
    umask: () => 0o022,
    stdin: () => ({ info: { dev: 0n, ino: 0n }, content: Buffer.from(stdin) }),
  };
  tools[tool]([tool, ...args], io, openFs, (status) => void statuses.push(status));
  // Exactly one status, always.
  expect(statuses).toHaveLength(1);
  return { code: statuses[0], out, err };
}

/** A minimal valid command line for each tool. */
const VALID: Record<string, string[]> = {
  chmod: ["600", "a"],
  chown: ["0", "a"],
  cp: ["a", "b"],
  mv: ["a", "b"],
  split: ["a"],
};

describe.each(Object.keys(tools))("%s, on any platform", (tool) => {
  it("answers --help and --version", () => {
    expect(invoke(tool, ["--help"])).toMatchObject({ code: 0, out: expect.stringContaining(tool) });
    expect(invoke(tool, ["--version"])).toMatchObject({ code: 0, out: expect.stringMatching(/\d\.\d/) });
  });

  it("reports a usage error", () => {
    const result = invoke(tool, ["--no-such-flag"]);
    expect(result.code).toBe(1);
    expect(result.err.startsWith(`${tool}: `)).toBe(true);
  });

  it("refuses with status 2 where safe file operations do not exist", () => {
    const result = invoke(tool, VALID[tool], { openFs: () => createNodeFs("win32") });
    expect(result).toMatchObject({ code: 2, out: "", err: expect.stringContaining("not supported on win32") });
  });
});

describe("options that are not implemented", () => {
  const never: OpenFs = () => {
    throw new Error("the filesystem must not be opened");
  };
  for (const [tool, args, message] of [
    ["cp", ["-a", "x", "y"], "-a"],
    ["cp", ["-i", "x", "y"], "-i"],
    ["cp", ["-l", "x", "y"], "-l"],
    ["cp", ["-s", "x", "y"], "-s"],
    ["cp", ["--preserve=mode", "x", "y"], "--preserve"],
    ["cp", ["--no-preserve=mode", "x", "y"], "--no-preserve"],
    ["cp", ["-R", "-L", "x", "y"], "-L with -R"],
    ["mv", ["-i", "x", "y"], "-i"],
    ["chmod", ["--reference=x", "600", "y"], "--reference"],
    ["chown", ["--reference=x", "0", "y"], "--reference"],
    ["chown", ["-R", "--dereference", "0", "y"], "--dereference with -R"],
    ["chown", ["0:", "y"], "OWNER:"],
  ] as const) {
    it(`${tool} ${args.join(" ")} is refused before anything is opened`, () => {
      const result = invoke(tool, [...args], { openFs: never });
      expect(result.code).toBe(2);
      expect(result.err).toContain(message);
    });
  }
});

describe.runIf(linux)("cp and mv", () => {
  beforeEach(() => {
    write("a", "a");
    write("b", "b");
    fs.mkdirSync(at("d"));
  });

  it("cp copies several sources, saying so with -v", () => {
    const result = invoke("cp", ["-v", at("a"), at("b"), at("d")]);
    expect(result).toMatchObject({ code: 0, err: "" });
    expect(result.out.split("\n")).toHaveLength(3);
    expect(read("d/b")).toBe("b");
  });

  it("cp carries on after a source that fails", () => {
    const result = invoke("cp", ["-t", at("d"), at("missing"), at("a")]);
    expect(result).toMatchObject({ code: 1, err: expect.stringContaining("cannot stat") });
    expect(read("d/a")).toBe("a");
  });

  it("mv moves several sources, saying so with -v", () => {
    const result = invoke("mv", ["-v", at("a"), at("b"), at("d")]);
    expect(result).toMatchObject({ code: 0, out: expect.stringContaining("renamed") });
    expect([there("a"), read("d/a")]).toEqual([false, "a"]);
  });

  it("mv carries on after a source that fails", () => {
    const result = invoke("mv", ["-t", at("d"), at("missing"), at("a")]);
    expect(result.code).toBe(1);
    expect(read("d/a")).toBe("a");
  });

  for (const tool of ["cp", "mv"]) {
    it(`${tool} rejects a missing destination, a bad one and an extra operand`, () => {
      expect(invoke(tool, [at("a")]).err).toContain("missing destination");
      expect(invoke(tool, [at("a"), at("b"), at("nowhere")])).toMatchObject({ code: 1 });
      expect(invoke(tool, ["-t", at("b"), at("a")]).err).toContain("not a directory");
      expect(invoke(tool, ["-T", at("a"), at("b"), at("d")]).err).toContain("extra operand");
      expect([read("a"), read("b")]).toEqual(["a", "b"]);
    });
  }
});

describe.runIf(linux)("chmod and chown", () => {
  const me = () => `${process.getuid!()}:${process.getgid!()}`;
  const mode = (name: string) => fs.statSync(at(name)).mode & 0o777;

  beforeEach(() => {
    fs.mkdirSync(at("d"));
    write("d/f", "f");
    fs.chmodSync(at("d/f"), 0o644);
  });

  it("chmod -v reports every entry, -c only the changed ones", () => {
    expect(invoke("chmod", ["-v", "644", at("d/f")]).out).toContain("changed from 0644 to 0644");
    expect(invoke("chmod", ["-c", "644", at("d/f")]).out).toBe("");
    expect(invoke("chmod", ["-c", "600", at("d/f")]).out).toContain("to 0600");
    expect(invoke("chmod", ["-R", "700", at("d")])).toMatchObject({ code: 0, out: "" });
    expect(mode("d/f")).toBe(0o700);
  });

  it("chmod reports a missing file and carries on; -f keeps quiet", () => {
    const loud = invoke("chmod", ["600", at("none"), at("d/f")]);
    expect(loud).toMatchObject({ code: 1, err: expect.stringContaining("none") });
    expect(mode("d/f")).toBe(0o600);
    expect(invoke("chmod", ["-f", "600", at("none")])).toMatchObject({ code: 1, err: "" });
    expect(invoke("chmod", ["-R", "-f", "600", at("none")])).toMatchObject({ code: 1, err: "" });
  });

  it("chmod rejects a bad mode before changing anything", () => {
    expect(invoke("chmod", ["u+q", at("d/f")])).toMatchObject({ code: 1, err: expect.stringContaining("invalid mode") });
    expect(mode("d/f")).toBe(0o644);
  });

  it("chown to the current owner is quiet, and -v says it was retained", () => {
    expect(invoke("chown", ["-c", me(), at("d/f")])).toMatchObject({ code: 0, out: "", err: "" });
    expect(invoke("chown", ["-R", "-v", me(), at("d")]).out).toContain("retained");
  });

  it("chown reports a bad owner and a missing file", () => {
    expect(invoke("chown", ["12abc", at("d/f")])).toMatchObject({ code: 1, err: expect.stringContaining("invalid user") });
    expect(invoke("chown", [me(), at("none")])).toMatchObject({ code: 1, err: expect.stringContaining("none") });
    expect(invoke("chown", ["-f", me(), at("none")])).toMatchObject({ code: 1, err: "" });
  });

  /** A real tree, but `chown` answers as the kernel would for a given user. */
  const asUser = (refused: boolean): OpenFs => () => {
    const real = createNodeFs("linux");
    return {
      openDir: (p) => {
        const dir = real.openDir(p);
        return {
          ...dir,
          pin: (name, follow) => ({
            ...dir.pin(name, follow),
            chown: () => {
              if (refused) throw new Error("operation not permitted");
            },
          }),
        };
      },
    };
  };

  it("chown says when it may not, and reports a change when it may", () => {
    const denied = invoke("chown", ["4321", at("d/f")], { openFs: asUser(true) });
    expect(denied).toMatchObject({ code: 1, err: expect.stringContaining("changing ownership") });
    expect(invoke("chown", ["-f", "4321", at("d/f")], { openFs: asUser(true) })).toMatchObject({ code: 1, err: "" });
    const allowed = invoke("chown", ["-c", "4321", at("d/f")], { openFs: asUser(false) });
    expect(allowed).toMatchObject({ code: 0, out: expect.stringContaining("changed ownership") });
    expect(invoke("chown", ["-v", "4321", at("d/f")], { openFs: asUser(false) }).out).toContain("4321");
  });
});

describe.runIf(linux)("split", () => {
  it("splits a named file by lines, bytes and chunks", () => {
    write("in", "1\n2\n3\n");
    const lines = invoke("split", ["--verbose", "-l", "2", at("in"), at("l-")]);
    expect(lines).toMatchObject({ code: 0, err: expect.stringContaining("creating file") });
    expect([read("l-aa"), read("l-ab")]).toEqual(["1\n2\n", "3\n"]);
    expect(invoke("split", ["-b", "4", "-d", at("in"), at("b-")]).code).toBe(0);
    expect(read("b-01")).toBe("3\n");
    expect(invoke("split", ["-n", "2", "-x", at("in"), at("n-")]).code).toBe(0);
    expect(read("n-00")).toBe("1\n2");
  });

  it("reads standard input when no file is named", () => {
    // The default prefix is relative, so give both operands.
    expect(invoke("split", ["-", at("s-")], { stdin: "hello\n" }).code).toBe(0);
    expect(read("s-aa")).toBe("hello\n");
  });

  it("reports what it cannot do", () => {
    write("in", "1\n");
    expect(invoke("split", [at("none")])).toMatchObject({ code: 1, err: expect.stringContaining("none") });
    expect(invoke("split", [tmp])).toMatchObject({ code: 1, err: expect.stringContaining("not a regular file") });
    expect(invoke("split", ["-l", "0", at("in")]).err).toContain("number of lines");
    fs.mkdirSync(at("dir"));
    expect(invoke("split", [at("in"), at("dir/")]).code).toBe(0);
    expect(invoke("split", [at("in"), at("absent/p-")])).toMatchObject({ code: 1 });
  });
});
