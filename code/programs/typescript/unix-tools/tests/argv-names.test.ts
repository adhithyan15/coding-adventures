/**
 * argv-names.test.ts -- a name Node could not decode is refused, never
 * substituted (#24007).
 *
 * `caf<byte E9>` typed on a command line arrives as `caf<U+FFFD>`, which is
 * the name of a *different* file. Here that other file (the decoy) is real,
 * and every case checks that nothing happened to it.
 */

import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { Parser, TEXT_OPERANDS } from "../src/unix-parser.js";
import { parseCommandLine, type ToolHost } from "../src/tool-io.js";
import { createArchive, run as tar } from "../src/tar.js";
import { run as realpath } from "../src/realpath.js";
import { run as pwd } from "../src/pwd.js";

const at = (name: string) => fileURLToPath(new URL(`../${name}`, import.meta.url));
const BAD = "caf\uFFFD";
const SHOWN = "caf\\u{FFFD}";

/** The messages `parse()` refuses `argv` with; empty if it accepts it. */
function refusals(argv: string[]): string[] {
  try {
    new Parser(at(`${argv[0]}.json`), argv).parse();
    return [];
  } catch (err) {
    return (err as { errors: Array<{ message: string }> }).errors.map((e) => e.message);
  }
}

describe("an operand that may name a file is refused", () => {
  it.each([
    ["cat", BAD],
    ["md5sum", "-c", BAD],
    ["wc", "ok", BAD],
    ["sort", "-o", BAD, "in"],
    ["sort", `--output=${BAD}`, "in"],
    ["sort", `-o${BAD}`, "in"],
    ["tar", "-c", "-f", BAD, "x"],
    ["tar", "-x", "-f", "a.tar", "-C", BAD],
    ["tar", "-c", "-f", "a.tar", "--exclude", BAD, "x"],
    ["split", "in", BAD],
    ["split", "--additional-suffix", BAD, "in"],
    ["cp", "-t", BAD, "in"],
    ["mv", "in", BAD],
    ["chmod", "--reference", BAD, "f"],
    ["chown", "--reference", BAD, "f"],
    ["touch", "-r", BAD, "f"],
    ["uniq", "in", BAD],
    ["xargs", "-a", BAD, "rm"],
    ["xargs", "rm", BAD],
    // The delimiter splits names that were decoded the same lossy way.
    ["xargs", "-d", BAD, "rm"],
    ["env", "rm", BAD],
    ["env", "-C", BAD, "pwd"],
    ["realpath", "--relative-to", BAD, "f"],
    ["rm", "--", BAD],
    ["grep", "x", BAD],
    // With -e or -f the first operand is a file, not the pattern.
    ["grep", "-e", "x", BAD],
  ])("%s %s ...", (...argv) => {
    expect(refusals(argv)).toEqual([expect.stringContaining(SHOWN)]);
  });

  it.each([
    ["echo", BAD],
    ["yes", BAD],
    ["grep", BAD, "f"],
    ["tr", BAD, "x"],
    ["cut", "-d", BAD, "-f", "1"],
    ["paste", "-d", BAD, "f"],
    ["sort", "-t", BAD, "f"],
    ["seq", "-s", BAD, "3"],
    ["xargs", "-E", BAD, "rm"],
  ])("but text is not a name: %s %s", (...argv) => {
    expect(refusals(argv)).toEqual([]);
  });

  it("the names no tool: ids in the text list exist in the specs", () => {
    for (const [tool, ids] of Object.entries(TEXT_OPERANDS)) {
      const spec = JSON.parse(fs.readFileSync(at(`${tool}.json`), "utf-8"));
      const known = [...(spec.arguments ?? []), ...(spec.flags ?? [])].map((x) => x.id);
      expect(known, tool).toEqual(expect.arrayContaining([...ids]));
    }
  });

  it("shows control characters and backslashes escaped too", () => {
    const [message] = refusals(["cat", "a\x1b\\b\uFFFD"]);
    expect(message).toContain("\\a\\x1b\\\\b\\u{FFFD}");
    expect(message).not.toContain("\x1b");
  });

  it("is reported by parseCommandLine before a filesystem is opened", () => {
    const seen = { err: "", status: [] as number[] };
    const io = { stdout: () => {}, stderr: (t: string) => void (seen.err += t), umask: () => 0o022 };
    const result = parseCommandLine("cp", at("cp.json"), ["cp", "in", BAD], io, (s) =>
      seen.status.push(s),
    );
    expect(result).toBeNull();
    expect(seen.status).toEqual([1]);
    expect(seen.err).toBe(`cp: unsupported file name (not UTF-8): '${SHOWN}'\n`);
  });
});

// ---------------------------------------------------------------------------
// The real programs, given a real name that is not UTF-8.
// ---------------------------------------------------------------------------

const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;

/**
 * Node can only pass strings to a child, so a shell makes the byte: the word
 * BADNAME in `words` becomes `caf` followed by the single byte 0xE9.
 */
function real(cwd: string, tool: string, words: string[]) {
  const line = words.map((w) => (w === "BADNAME" ? '"$bad"' : `'${w}'`)).join(" ");
  return spawnSync(
    "sh",
    ["-c", `bad="$(printf 'caf\\351')"; exec "$0" --import "$1" "$2" ${line}`,
      process.execPath, TSX, at(`src/${tool}.ts`)],
    { cwd, input: "new\n", encoding: "utf-8", timeout: 30_000 },
  );
}

// Only Linux file systems let such a name exist.
describe.skipIf(process.platform !== "linux")("the real CLI never touches the decoy", () => {
  let dir = "";
  beforeEach(() => {
    dir = fs.mkdtempSync(path.join(os.tmpdir(), "argv-names-"));
  });
  afterEach(() => {
    fs.rmSync(dir, { recursive: true, force: true });
  });

  const uid = String(process.getuid?.() ?? 0);

  it.each<[string, string, string[], ("file" | "dir")?, string?]>([
    ["read-only", "cat", ["BADNAME"]],
    ["read-only", "md5sum", ["BADNAME"]],
    ["read-only", "wc", ["BADNAME"]],
    ["writing", "sort", ["-o", "BADNAME", "in"]],
    ["writing", "tee", ["BADNAME"]],
    ["writing", "cp", ["in", "BADNAME"]],
    ["writing", "mv", ["BADNAME", "moved"]],
    ["writing", "split", ["in", "BADNAME"], "file", `${BAD}aa`],
    ["deleting", "rm", ["-f", "BADNAME"]],
    ["deleting", "rmdir", ["BADNAME"], "dir"],
    ["metadata", "chmod", ["600", "BADNAME"]],
    ["metadata", "chown", [uid, "BADNAME"]],
    ["metadata", "touch", ["BADNAME"]],
  ])("%s: %s", (_family, tool, words, kind = "file", decoyName = BAD) => {
    const decoy = path.join(dir, decoyName);
    fs.writeFileSync(path.join(dir, "in"), "b\na\n");
    // The file the caller means, made through a byte path.
    const meant = Buffer.concat([Buffer.from(`${dir}/`), Buffer.from("caf\xe9", "latin1")]);
    if (kind === "dir") {
      fs.mkdirSync(meant);
      fs.mkdirSync(decoy);
    } else {
      fs.writeFileSync(meant, "meant\n");
      fs.writeFileSync(decoy, "decoy\n");
    }
    const names = () => fs.readdirSync(dir, { encoding: "buffer" }).map((n) => n.toString("hex")).sort();
    const state = () => {
      const s = fs.statSync(decoy, { bigint: true });
      return [s.ino, s.mode, s.uid, s.size, s.mtimeNs, s.ctimeNs];
    };
    const [namesBefore, stateBefore] = [names(), state()];

    const result = real(dir, tool, words);

    expect(result.status).toBeGreaterThan(0);
    expect(result.stderr).toContain(SHOWN);
    expect(result.stdout).toBe("");
    expect(names()).toEqual(namesBefore);
    expect(state()).toEqual(stateBefore);
    if (kind === "file") expect(fs.readFileSync(decoy, "utf-8")).toBe("decoy\n");
  }, 40_000);
});

// ---------------------------------------------------------------------------
// A delimiter that is one raw byte (`xargs -d`).
// ---------------------------------------------------------------------------

describe.skipIf(process.platform !== "linux")("xargs never splits at a lossy delimiter", () => {
  let dir = "";
  beforeEach(() => {
    dir = fs.mkdtempSync(path.join(os.tmpdir(), "argv-names-"));
  });
  afterEach(() => {
    fs.rmSync(dir, { recursive: true, force: true });
  });

  it("removes nothing", () => {
    fs.writeFileSync(path.join(dir, "caf"), "keep\n");
    fs.writeFileSync(path.join(dir, "other"), "keep\n");
    // stdin: caf, E9, FE, other. Decoded, both bytes are U+FFFD.
    const result = spawnSync(
      "sh",
      ["-c", `printf 'caf\\351\\376other' | "$0" --import "$1" "$2" -d "$(printf '\\376')" rm`,
        process.execPath, TSX, at("src/xargs.ts")],
      { cwd: dir, encoding: "utf-8", timeout: 30_000 },
    );
    expect(result.status).toBeGreaterThan(0);
    expect(result.stderr).toContain("\\u{FFFD}");
    expect(fs.readdirSync(dir).sort()).toEqual(["caf", "other"]);
  }, 40_000);
});

// ---------------------------------------------------------------------------
// A working directory whose name is not UTF-8.
// ---------------------------------------------------------------------------

/** A host that is somewhere it cannot name, or wherever `cwd` says. */
function hostIn(cwd: () => string, args: string[]) {
  const seen = { out: "", err: "", status: undefined as number | undefined };
  const host = {
    argv: ["node", "tool", ...args],
    platform: "linux",
    env: {},
    cwd,
    stdout: { write: (t: string) => ((seen.out += t), true) },
    stderr: { write: (t: string) => (seen.err += t) },
    readDevStdin: () => Buffer.alloc(1024),
    exit: (status = 0) => {
      seen.status = status;
      throw new Error("exit");
    },
  } as unknown as ToolHost & { exitCode?: number };
  return { host, seen, status: () => seen.status ?? host.exitCode ?? 0 };
}

describe("a tool refuses to build a path on a lossy working directory", () => {
  it.each<[string, (host: ToolHost) => void, string[]]>([
    ["tar -c", tar, ["-c", "-f", "a.tar", "x"]],
    ["tar -c -C rel", tar, ["-c", "-f", "a.tar", "-C", "sub", "x"]],
    ["tar -x", tar, ["-x"]],
    ["realpath", realpath, ["x"]],
    ["realpath -s", realpath, ["-s", "x"]],
    ["realpath -m", realpath, ["-m", "x"]],
    ["realpath --relative-to", realpath, ["--relative-to", "d", "/"]],
    ["pwd", pwd, []],
    ["pwd -P", pwd, ["-P"]],
  ])("%s", (name, run, args) => {
    const { host, seen, status } = hostIn(() => `/nowhere/${BAD}`, args);
    try {
      run(host);
    } catch {}
    expect(status()).toBeGreaterThan(0);
    expect(seen.out).toBe("");
    expect(seen.err).toContain(`${name.split(" ")[0]}: `);
    expect(seen.err).toContain(`'/nowhere/${SHOWN}'`);
  });

  it("does not ask for it when every path is absolute", () => {
    const { host, seen, status } = hostIn(
      () => {
        throw new Error("asked");
      },
      ["-s", "/a/../b"],
    );
    realpath(host);
    expect([seen.out, seen.err, status()]).toEqual(["/b\n", "", 0]);
  });
});

describe.skipIf(process.platform !== "linux")("the real CLI in a directory named in Latin-1", () => {
  let dir = "";
  /** The look-alike, and the real directory's path as bytes. */
  let decoy = "";
  let meant: (name?: string) => Buffer;
  beforeEach(() => {
    dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), "argv-cwd-")));
    decoy = path.join(dir, `${BAD}.d`);
    meant = (name = "") =>
      Buffer.concat([Buffer.from(`${dir}/`), Buffer.from("caf\xe9.d", "latin1"), Buffer.from(`/${name}`)]);
    fs.mkdirSync(decoy);
    fs.mkdirSync(meant());
    fs.writeFileSync(path.join(decoy, "x"), "decoy\n");
    fs.writeFileSync(meant("x"), "meant\n");
    fs.writeFileSync(path.join(dir, "x"), "archived\n");
    fs.writeFileSync(path.join(dir, "in.tar"), createArchive(["x"], dir).buffer);
  });
  afterEach(() => {
    fs.rmSync(dir, { recursive: true, force: true });
  });

  /** Run a tool from inside the real directory, or from `dir` itself. */
  const real = (tool: string, words: string[], inside = true) =>
    spawnSync(
      "sh",
      ["-c", `${inside ? `cd "$(printf 'caf\\351.d')" && ` : ""}exec "$0" --import "$@"`,
        process.execPath, TSX, at(`src/${tool}.ts`), ...words],
      { cwd: dir, encoding: "utf-8", timeout: 30_000 },
    );
  const decoyIsUntouched = () => {
    expect(fs.readdirSync(decoy)).toEqual(["x"]);
    expect(fs.readFileSync(path.join(decoy, "x"), "utf-8")).toBe("decoy\n");
  };

  it.each<[string, string, string[]]>([
    ["tar create", "tar", ["-cf", "../a.tar", "x"]],
    ["tar create, relative -C", "tar", ["-cf", "../a.tar", "-C", ".", "x"]],
    ["tar extract", "tar", ["-xf", "../in.tar"]],
    ["tar extract, relative -C", "tar", ["-xf", "../in.tar", "-C", "."]],
    ["realpath", "realpath", ["x"]],
    ["pwd", "pwd", []],
  ])("%s refuses", (_case, tool, words) => {
    const result = real(tool, words);
    expect(result.status).toBeGreaterThan(0);
    expect(result.stdout).toBe("");
    expect(result.stderr).toContain(`${SHOWN}.d'`);
    expect(fs.existsSync(path.join(dir, "a.tar"))).toBe(false);
    expect(fs.readFileSync(meant("x"), "utf-8")).toBe("meant\n");
    decoyIsUntouched();
  }, 40_000);

  // The shell's `cd` exported PWD, which did not decode either (#24028).
  it("env starts nothing while PWD names that directory", () => {
    const result = real("env", ["rm", "x"]);
    expect(result.status).toBe(126);
    expect(result.stderr).toBe("env: unsupported environment variable (not UTF-8): 'PWD'\n");
    expect(fs.readFileSync(meant("x"), "utf-8")).toBe("meant\n");
    decoyIsUntouched();
  }, 40_000);

  it("env, with PWD unset, runs the command where it really is", () => {
    const result = real("env", ["-u", "PWD", "-u", "OLDPWD", "rm", "x"]);
    expect([result.status, result.stderr]).toEqual([0, ""]);
    expect(fs.existsSync(meant("x"))).toBe(false);
    decoyIsUntouched();
  }, 40_000);

  it.each<[string, string, string[]]>([
    ["tar -C", "tar", ["-xf", "in.tar", "-C", "link"]],
    ["realpath", "realpath", ["link/x"]],
  ])("%s refuses a link that leads there", (_case, tool, words) => {
    fs.symlinkSync(Buffer.from("caf\xe9.d", "latin1"), path.join(dir, "link"));
    const result = real(tool, words, false);
    expect(result.status).toBeGreaterThan(0);
    expect(result.stdout).toBe("");
    expect(result.stderr).toContain(SHOWN);
    expect(fs.readFileSync(meant("x"), "utf-8")).toBe("meant\n");
    decoyIsUntouched();
  }, 40_000);

  // Two hops. Resolving in JavaScript decodes `hop`'s target, walks on into
  // the look-alike, and follows *its* link to a path with no U+FFFD left.
  it.each<[string, string, string[]]>([
    ["tar -C", "tar", ["-xf", "in.tar", "-C", "hop"]],
    ["realpath", "realpath", ["hop/f"]],
  ])("%s is not led on by a link inside the look-alike", (_case, tool, words) => {
    const victim = path.join(dir, "victim");
    fs.mkdirSync(victim);
    fs.writeFileSync(path.join(victim, "f"), "victim\n");
    fs.mkdirSync(meant("inner"));
    fs.writeFileSync(meant("inner/f"), "meant\n");
    fs.symlinkSync("../victim", path.join(decoy, "inner"));
    fs.symlinkSync(Buffer.from("caf\xe9.d/inner", "latin1"), path.join(dir, "hop"));

    const result = real(tool, words, false);

    expect(result.status).toBeGreaterThan(0);
    expect(result.stdout).toBe("");
    expect(result.stderr).toContain(SHOWN);
    expect(fs.readdirSync(victim)).toEqual(["f"]);
    expect(fs.readFileSync(path.join(victim, "f"), "utf-8")).toBe("victim\n");
  }, 40_000);
});
