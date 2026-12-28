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
import { calculateMode, liftDashMode, run as chmod } from "../src/chmod.js";
import { run as chown } from "../src/chown.js";
import { run as cp } from "../src/cp.js";
import { run as mv } from "../src/mv.js";
import { run as split, type SplitIo } from "../src/split.js";
import { createNodeIo, isEntry, runAsProgram, type Process, type Stdin } from "../src/node-io.js";
import { fileOperands, operands, Parser } from "../src/unix-parser.js";
import { printable } from "../src/tool-io.js";
import { fileURLToPath, pathToFileURL } from "node:url";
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
    stdin: () => {
      let rest = Buffer.from(stdin);
      return {
        info: { dev: 0n, ino: 0n },
        size: null,
        read(buffer) {
          const n = rest.copy(buffer);
          rest = rest.subarray(n);
          return n;
        },
        close: () => {},
      };
    },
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

describe.runIf(linux)("F1: `--` after the mode or owner ends the options", () => {
  /** A victim, and a link to it planted under the name "--". */
  beforeEach(() => {
    write("victim", "v");
    fs.chmodSync(at("victim"), 0o600);
    fs.symlinkSync("victim", at("--"));
    write("f", "f");
  });
  const mode = (name: string) => fs.statSync(at(name)).mode & 0o777;

  // The planted link is relative, so it is only dangerous from inside `tmp`;
  // `operands.test.ts` runs that. Here: what reaches the tool.
  const files = (tool: string, argv: string[]) => {
    const parsed = new Parser(fileURLToPath(new URL(`../${tool}.json`, import.meta.url)), argv).parse();
    return {
      raw: operands(parsed as never).files,
      ...fileOperands(parsed, argv, operands(parsed as never).files as string[]),
    };
  };

  for (const [tool, first] of [["chmod", "666"], ["chown", "0"]]) {
    it(`CWE-88: ${tool} does not take it for a file`, () => {
      // Negative control: the parser alone hands "--" over as a file.
      expect(files(tool, [tool, first, "--", "f"])).toEqual({ raw: ["--", "f"], files: ["f"], late: null });
      expect(files(tool, [tool, "-R", first, "f", "--", "-x"]).files).toEqual(["f", "-x"]);
    });

    it(`${tool} keeps a "--" that follows an earlier one`, () => {
      expect(files(tool, [tool, "--", first, "--", "f"]).files).toEqual(["--", "f"]);
    });

    it(`${tool} then reports a missing operand`, () => {
      const result = invoke(tool, [first, "--"]);
      expect(result).toMatchObject({ code: 1, err: expect.stringContaining("missing file operand") });
    });
  }

  it("CWE-59: chmod 666 -- f changes f and leaves the victim", () => {
    expect(invoke("chmod", ["666", "--", at("f")]).code).toBe(0);
    expect([mode("f"), mode("victim")]).toEqual([0o666, 0o600]);
  });
});

describe("messages", () => {
  it("CWE-150: escape control characters in names", () => {
    expect(printable("a\nb\x1b[31m\x9b")).toBe("a\\x0ab\\x1b[31m\\x9b");
    const hostile = invoke("chmod", ["--\x1b[2J"]);
    expect(hostile.err).not.toContain("\x1b");
  });

  it.runIf(linux)("keep one line per file, however it is named", () => {
    write("a\nb", "x");
    const result = invoke("cp", ["-v", at("a\nb"), at("c")]);
    expect(result.out).toContain("/a'$'\\n''b' -> ");
    expect(result.out.trimEnd().split("\n")).toHaveLength(1);
  });
});

describe.runIf(linux)("split input", () => {
  it("-n needs an input of known size", () => {
    const result = invoke("split", ["-n", "2", "-", at("p-")], { stdin: "abcd" });
    expect(result).toMatchObject({ code: 1, err: expect.stringContaining("size of the input") });
    expect(fs.readdirSync(tmp)).toEqual([]);
  });

  it("-a is capped", () => {
    write("in", "x\n");
    expect(invoke("split", ["-a", "1000000", at("in")]).err).toContain("at most 32");
  });
});

describe("the process boundary", () => {
  const self = fileURLToPath(new URL("../src/cp.ts", import.meta.url));
  const url = pathToFileURL(self).href;
  const fake = (script: string | undefined) => {
    const written: string[] = [];
    const host: Process = {
      argv: ["node", script as string, "--version"],
      platform: "linux",
      stdout: { write: (t) => written.push(`out:${t}`) },
      stderr: { write: (t) => written.push(`err:${t}`) },
      umask: () => 0o027,
    };
    return { host, written };
  };

  it("F9: runs only as the program named on the command line", () => {
    expect(isEntry(url, self)).toBe(true);
    expect(isEntry(url, self.replace(/\.ts$/, ""))).toBe(true);
    expect(isEntry(url, undefined)).toBe(false);
    expect(isEntry(url, "/no/such/script")).toBe(false);
    expect(isEntry(url, fileURLToPath(import.meta.url))).toBe(false);
  });

  it("accepts the .js name a loader maps to a .ts entry", () => {
    expect(isEntry(url, self.replace(/\.ts$/, ".js"))).toBe(true);
    expect(isEntry(url, self.replace(/cp\.ts$/, "mv.js"))).toBe(false);
  });

  it("accepts the .jsx name too, which tsx maps the same way", () => {
    expect(isEntry(url, self.replace(/\.ts$/, ".jsx"))).toBe(true);
    expect(isEntry(url, self.replace(/cp\.ts$/, "mv.jsx"))).toBe(false);
  });

  it.each([".js", ".jsx"])("does not take an existing %s file for the .ts beside it", (ext) => {
    write("t.ts", "");
    const entry = pathToFileURL(at("t.ts")).href;
    expect(isEntry(entry, at(`t${ext}`))).toBe(true);
    write(`t${ext}`, "");
    expect(isEntry(entry, at(`t${ext}`))).toBe(false);
  });

  it("wires argv, output and the exit status", () => {
    const { host, written } = fake(self);
    runAsProgram(url, (argv, io, openFs, exit) => {
      expect(argv).toBe(host.argv);
      expect(io.umask()).toBe(0o027);
      io.stdout("o");
      io.stderr("e");
      if (linux) expect(openFs().euid).toBe(process.geteuid!());
      exit(3);
    }, host);
    expect([written, host.exitCode]).toEqual([["out:o", "err:e"], 3]);
  });

  it("does nothing when imported", () => {
    const { host } = fake("/no/such/script");
    runAsProgram(url, () => expect.unreachable(), host);
    expect(host.exitCode).toBeUndefined();
  });

  it("reads standard input, waiting when nothing has arrived yet", () => {
    let calls = 0;
    const stdin: Stdin = {
      stat: () => ({ dev: 1n, ino: 2n, size: 9n, isFile: () => calls === 0 }),
      read: () => {
        calls++;
        if (calls === 1) throw Object.assign(new Error("later"), { code: "EAGAIN" });
        if (calls === 3) throw Object.assign(new Error("broken"), { code: "EIO" });
        return 4;
      },
    };
    const input = createNodeIo(fake(self).host, stdin).stdin();
    expect(input.size).toBe(9);
    expect(input.read(new Uint8Array(8))).toBe(4);
    expect(() => input.read(new Uint8Array(8))).toThrow("broken");
    expect(createNodeIo(fake(self).host, stdin).stdin().size).toBeNull();
    input.close();
  });

  it("describes the real standard input by default", () => {
    const input = createNodeIo(fake(self).host).stdin();
    expect(typeof input.info.ino).toBe("bigint");
    // A read of no bytes never blocks.
    expect(input.read(new Uint8Array(0))).toBe(0);
  });
});

describe.runIf(linux)("N1: an option typed after the mode or owner", () => {
  beforeEach(() => {
    write("victim", "v");
    fs.chmodSync(at("victim"), 0o600);
    write("f", "f");
    fs.chmodSync(at("f"), 0o600);
  });
  const mode = (name: string) => fs.statSync(at(name)).mode & 0o777;

  for (const [tool, first] of [["chmod", "666"], ["chown", "0"]]) {
    for (const word of ["-v", "-R", "-", "--help"]) {
      it(`CWE-88: ${tool} ${first} ${word} f is refused and changes nothing`, () => {
        const never: OpenFs = () => {
          throw new Error("the filesystem must not be opened");
        };
        for (const args of [[first, word, at("f")], [first, at("f"), word]]) {
          const result = invoke(tool, args, { openFs: never });
          expect(result).toMatchObject({ code: 1, out: "", err: expect.stringContaining("put options first") });
        }
        expect(mode("f")).toBe(0o600);
      });
    }

    it(`${tool} takes a dash name after "--"`, () => {
      const parsed = (argv: string[]) => {
        const spec = fileURLToPath(new URL(`../${tool}.json`, import.meta.url));
        const result = new Parser(spec, argv).parse();
        return fileOperands(result, argv, operands(result).files as string[]);
      };
      expect(parsed([tool, first, "--", "-v", "-"])).toEqual({ files: ["-v", "-"], late: null });
      expect(parsed([tool, "--", first, "-v"])).toEqual({ files: ["-v"], late: null });
      expect(parsed([tool, "-v", first, "./-v"])).toEqual({ files: ["./-v"], late: null });
    });
  }
});

describe("a chmod mode that starts with '-'", () => {
  const MODES = ["-x", "-w,u+x", "-rwx", "-0", "-X", "-s", "-t", "-u+x", "-r", "-022"];

  it.each(MODES)("%s is lifted out as the mode", (word) => {
    expect(liftDashMode(["chmod", word, "f"])).toEqual({ argv: ["chmod", "=", "f"], mode: word, extra: null });
    // Before and after real options.
    expect(liftDashMode(["node", "x", "-v", word, "-R", "f"])).toEqual({
      argv: ["node", "x", "-v", "-R", "=", "f"],
      mode: word,
      extra: null,
    });
  });

  it.each(["-R", "-c", "-f", "-v", "-Rv", "-z", "-rv", "--help", "-", "--"])("%s is not a mode", (word) => {
    expect(liftDashMode(["chmod", word, "f"]).mode).toBeNull();
  });

  it("is not looked for after the first operand or after `--`", () => {
    for (const argv of [["chmod", "600", "-x", "f"], ["chmod", "--", "-x", "f"]]) {
      expect(liftDashMode(argv)).toEqual({ argv, mode: null, extra: null });
    }
  });

  it("follows GNU's grammar", () => {
    for (const [word, from, to] of [
      ["-x", 0o755, 0o644],
      ["-rwx", 0o777, 0o000],
      ["-w,u+x", 0o666, 0o544],
      ["-0", 0o644, 0o644],
      ["-022", 0o666, 0o644],
      ["+111", 0o644, 0o755],
      ["=700", 0o644, 0o700],
      ["g=u", 0o640, 0o660],
      ["o=g", 0o750, 0o755],
      ["u=o", 0o750, 0o050],
      ["u+x-r", 0o600, 0o300],
    ] as const) {
      expect([word, calculateMode(word, from, false)]).toEqual([word, to]);
    }
    // Remove whatever the owner has, from everyone, then add execute.
    expect(calculateMode("-u+x", 0o754, false)).toBe(0o111);
    expect(calculateMode("=700", 0o2755, true)).toBe(0o700);
    expect(() => calculateMode("u+ux", 0, false)).toThrow(/invalid mode/);
    expect(() => calculateMode("u+7", 0, false)).toThrow(/invalid mode/);
  });
});

describe.runIf(linux)("chmod with a dash mode, on files", () => {
  const mode = (name: string) => fs.statSync(at(name)).mode & 0o777;
  beforeEach(() => {
    write("f", "f");
    fs.chmodSync(at("f"), 0o755);
    write("victim", "v");
    fs.chmodSync(at("victim"), 0o755);
  });

  it.each([["-x"], ["-v", "-x"], ["-x", "-v"], ["-x", "--"]])("chmod %s %s f removes execute", (...words) => {
    expect(invoke("chmod", [...words, at("f")])).toMatchObject({ code: 0, err: "" });
    expect([mode("f"), mode("victim")]).toEqual([0o644, 0o755]);
  });

  it("-r removes read; -R recurses", () => {
    expect(invoke("chmod", ["-r", at("f")])).toMatchObject({ code: 0 });
    expect(mode("f")).toBe(0o311);
    fs.mkdirSync(at("d"));
    write("d/g", "g");
    expect(invoke("chmod", ["-R", "700", at("d")]).code).toBe(0);
    expect(mode("d/g")).toBe(0o700);
  });

  it("says when the umask left a permission in place, as GNU does", () => {
    fs.chmodSync(at("f"), 0o666);
    const result = invoke("chmod", ["-w", at("f")]);
    expect(result).toMatchObject({ code: 1, err: expect.stringContaining("r--rw-rw-, not r--r--r--") });
    expect(mode("f")).toBe(0o466);
    // Not for the same mode written after `--`, which GNU does not report.
    fs.chmodSync(at("f"), 0o666);
    expect(invoke("chmod", ["--", "-w", at("f")])).toMatchObject({ code: 0, err: "" });
  });

  it.each([
    [["-x", "-w", "f"], "write '-x,-w'"],
    [["600", "-x"], "put options first"],
    [["-x", "f", "-v"], "put options first"],
    [["-v", "600", "-x"], "put options first"],
    [["-x", "f", "-w"], "put options first"],
  ])("CWE-88: chmod %j is still refused", (words, message) => {
    const never: OpenFs = () => {
      throw new Error("the filesystem must not be opened");
    };
    const result = invoke("chmod", words, { openFs: never });
    expect(result).toMatchObject({ code: 1, err: expect.stringContaining(message) });
    expect(result.err).not.toContain("'-- ");
    expect([mode("f"), mode("victim")]).toEqual([0o755, 0o755]);
  });
});
