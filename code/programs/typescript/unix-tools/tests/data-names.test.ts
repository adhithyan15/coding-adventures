/**
 * data-names.test.ts -- a file name that arrives as *data* and could not be
 * decoded is refused, never substituted (#24028).
 *
 * `argv-names.test.ts` covers names typed on the command line. Here they come
 * from standard input, a list file, a directory, an archive or `PATH`. Each
 * time the name is `caf<byte E9>`, and beside it sits its look-alike
 * `caf<U+FFFD>`, which nothing may read, write or delete.
 */

import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { spawnReal } from "./real-cli.js";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { diskUsage, run as du, type DuOptions } from "../src/du.js";
import { listDirectory, run as ls, type ListOptions } from "../src/ls.js";
import { diffDirectories, run as diff, type DiffOptions } from "../src/diff.js";
import { executeCommand, run as xargs, runXargs, type XargsOptions } from "../src/xargs.js";
import {
  createHeaderBlock,
  extractArchive,
  listArchive,
  parseHeaderBlock,
  run as tar,
} from "../src/tar.js";
import { run as env } from "../src/env.js";
import { run as df } from "../src/df.js";
import type { ToolHost } from "../src/tool-io.js";
import { lossyEnvironment } from "../src/unix-parser.js";
import { getUserInfo, run as id } from "../src/id.js";
import { systemId } from "../src/system-id.js";
import { checksummed } from "./fixtures/tar-checksum.js";

const at = (name: string) => fileURLToPath(new URL(`../${name}`, import.meta.url));
const BAD = "caf\uFFFD";
const SHOWN = "caf\\u{FFFD}";
/** The name meant: `caf` and the one byte 0xE9. */
const RAW = Buffer.from("caf\xe9", "latin1");

let dir = "";
beforeEach(() => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), "data-names-"));
});
afterEach(() => {
  fs.rmSync(dir, { recursive: true, force: true });
});

/** A path under `dir`, as bytes: `parts` may be strings or raw names. */
const bytes = (...parts: Array<string | Buffer>): Buffer =>
  Buffer.concat([
    Buffer.from(dir),
    ...parts.flatMap((part) => [Buffer.from("/"), Buffer.from(part)]),
  ]);

const write = (name: string | Buffer, text: string | Buffer, ...under: Array<string | Buffer>) =>
  fs.writeFileSync(bytes(...under, name), text);

/** A one-entry archive whose name field holds exactly these bytes. */
function archive(name: Buffer, body: string): Buffer {
  const header = createHeaderBlock({
    name: "x", mode: 0o644, uid: 0, gid: 0, size: body.length, mtime: 0, typeflag: "0", linkname: "",
  });
  name.copy(header, 0);
  checksummed(header);
  const data = Buffer.alloc(512);
  data.write(body);
  return Buffer.concat([header, data, Buffer.alloc(1024)]);
}

// ---------------------------------------------------------------------------
// The real programs. One program start each.
// ---------------------------------------------------------------------------

const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;

/** `script` runs in `dir`; `"$@"` in it starts the tool. */
function sh(script: string, tool: string) {
  return spawnReal(
    "sh",
    ["-c", `bad="$(printf 'caf\\351')"\n${script}`, "sh", process.execPath, "--import", TSX,
      at(`src/${tool}.ts`)],
    { cwd: dir, encoding: "utf-8", timeout: 30_000 },
  );
}

/** Every path under `root`, in hex, with what each holds. */
function snapshot(root: Buffer): string[] {
  return fs
    .readdirSync(root, { encoding: "buffer", withFileTypes: true })
    .flatMap((entry) => {
      const full = Buffer.concat([root, Buffer.from("/"), entry.name]);
      const stat = fs.lstatSync(full, { bigint: true });
      const holds = stat.isFile() ? fs.readFileSync(full, "hex") : String(stat.mode);
      const here = `${full.toString("hex")} ${stat.ino} ${stat.mode} ${stat.mtimeNs} ${holds}`;
      return entry.isDirectory() ? [here, ...snapshot(full)] : [here];
    })
    .sort();
}

/** The named file and its look-alike, in `under`. */
function pair(...under: string[]) {
  write(RAW, "meant\n", ...under);
  write(BAD, "decoy-contents\n", ...under);
}

// Only Linux file systems let such a name exist.
describe.skipIf(process.platform !== "linux")("the real CLI never touches the look-alike", () => {
  it.each<[string, string]>([
    ["stdin", `printf 'other\\ncaf\\351\\n' | "$@" rm`],
    ["stdin, -0", `printf 'other\\0caf\\351\\0' | "$@" -0 rm`],
    ["stdin, -d", `printf 'other,caf\\351' | "$@" -d , rm`],
    ["stdin, -I", `printf 'other\\ncaf\\351\\n' | "$@" -I '{}' rm '{}'`],
    ["-a FILE", `printf 'other\\ncaf\\351\\n' > list; "$@" -a list rm`],
  ])("xargs removes nothing: %s", (_case, script) => {
    pair();
    write("other", "keep\n");
    write("list", "");
    const before = snapshot(bytes()).filter((line) => !line.startsWith(bytes("list").toString("hex")));
    const result = sh(script, "xargs");
    expect(result.status).toBe(1);
    expect(result.stderr).toContain(SHOWN);
    const after = snapshot(bytes()).filter((line) => !line.startsWith(bytes("list").toString("hex")));
    expect(after).toEqual(before);
  }, 40_000);

  it("tar -c refuses a directory entry, and writes no archive", () => {
    fs.mkdirSync(bytes("d"));
    pair("d");
    const result = sh(`"$@" -cf a.tar d`, "tar");
    expect(result.status).toBe(2);
    expect(result.stderr).toContain(`unsupported file name (not UTF-8): 'd/${SHOWN}'`);
    expect(fs.existsSync(bytes("a.tar"))).toBe(false);
  }, 40_000);

  it("tar -c refuses a link target, and writes no archive", () => {
    fs.mkdirSync(bytes("d"));
    fs.symlinkSync(RAW, bytes("d", "link"));
    const result = sh(`"$@" -cf a.tar d`, "tar");
    expect(result.status).toBe(2);
    expect(result.stderr).toContain(`unsupported file name (not UTF-8): '${SHOWN}'`);
    expect(fs.existsSync(bytes("a.tar"))).toBe(false);
  }, 40_000);

  it.each<[string, Buffer]>([
    ["a byte that is not UTF-8", RAW],
    ["U+FFFD itself", Buffer.from(BAD)],
  ])("tar -x writes nothing for a member named with %s", (_case, name) => {
    pair();
    // What reading the field as ASCII made of byte E9: the high bit dropped.
    write("cafi", "decoy-contents\n");
    // A harmless member first: the whole archive is refused.
    const first = archive(Buffer.from("first"), "new\n").subarray(0, 1024);
    write("in.tar", Buffer.concat([first, archive(name, "new\n")]));
    const before = snapshot(bytes());
    const result = sh(`"$@" -xf in.tar`, "tar");
    expect(result.status).toBe(2);
    expect(result.stderr).toContain(SHOWN);
    expect(snapshot(bytes())).toEqual(before);
  }, 40_000);

  it("tar -t reports such a member, escaped, and lists the rest", () => {
    write("in.tar", Buffer.concat([archive(RAW, "a").subarray(0, 1024), archive(Buffer.from("caf\u00e9"), "b")]));
    const result = sh(`"$@" -tf in.tar`, "tar");
    expect(result.status).toBe(2);
    expect(result.stdout).toBe("caf\u00e9\n");
    expect(result.stderr).toContain(SHOWN);
  }, 40_000);

  it.each<[string, string[]]>([
    ["du", ["-a", "-d", "9"]],
    ["ls", ["-l"]],
  ])("%s says nothing about it", (tool, flags) => {
    fs.mkdirSync(bytes("d"));
    pair("d");
    write("ok", "fine\n", "d");
    const result = sh(`"$@" ${flags.join(" ")} d`, tool);
    expect(result.status).toBe(1);
    expect(result.stderr).toContain(`d/${SHOWN}`);
    expect(result.stdout).not.toContain(BAD);
    expect(result.stdout).toContain("ok");
  }, 40_000);

  it("diff -r compares the rest and never shows it", () => {
    for (const side of ["a", "b"]) {
      fs.mkdirSync(bytes(side));
      write(RAW, `${side}-meant\n`, side);
      write(BAD, `${side}-decoy\n`, side);
      write("ok", `${side}-ok\n`, side);
    }
    const result = sh(`"$@" -r a b`, "diff");
    expect(result.status).toBe(2);
    expect(result.stderr).toContain(`a/${SHOWN}`);
    expect(result.stdout).toContain("a-ok");
    expect(result.stdout).not.toContain("decoy");
  }, 40_000);

  it.each<[string, string, string]>([
    ["cp -R", "cp", `"$@" -R d out`],
    ["chmod -R", "chmod", `"$@" -R 700 d`],
    ["chown -R", "chown", `"$@" -R ${process.getuid?.() ?? 0} d`],
  ])("%s leaves the look-alike alone", (_case, tool, script) => {
    fs.mkdirSync(bytes("d"));
    pair("d");
    const before = snapshot(bytes("d"));
    const result = sh(script, tool);
    expect(result.status).toBeGreaterThan(0);
    expect(result.stderr).toContain(SHOWN);
    expect(snapshot(bytes("d"))).toEqual(before);
    if (tool === "cp") expect(fs.readdirSync(bytes("out"))).toEqual([]);
  }, 40_000);

  // PATH is a list of names, and finding a program reads it as one.
  it.each<[string, string, string]>([
    ["env", "env", `"$@" prog`],
    ["xargs", "xargs", `"$@" prog </dev/null`],
    ["df", "df", `"$@"`],
  ])("%s does not look for a program in a look-alike directory", (_case, tool, script) => {
    fs.mkdirSync(bytes(RAW));
    fs.mkdirSync(bytes(BAD));
    for (const name of ["prog", "df"]) {
      write(name, "#!/bin/sh\necho DECOY > ran\n", BAD);
      fs.chmodSync(bytes(BAD, name), 0o755);
    }
    const result = sh(`PATH="$PWD/$bad:$PATH"; export PATH\n${script}`, tool);
    expect(result.status).toBeGreaterThan(0);
    expect(result.stderr).toContain("environment variable (not UTF-8): 'PATH'");
    // The variable is named; what it holds is not printed.
    expect(result.stderr).not.toContain(SHOWN);
    expect(fs.existsSync(bytes("ran"))).toBe(false);
  }, 40_000);

  // A child is handed the PATH too, re-encoded from the decoded text, so it
  // names the look-alike directory: naming the program with a "/" is no help,
  // since that program looks others up.
  const lookalikePath = (): void => {
    fs.mkdirSync(bytes(RAW));
    fs.mkdirSync(bytes(BAD));
    write("id", "#!/bin/sh\necho LOOKALIKE\necho ran > ran\n", BAD);
    fs.chmodSync(bytes(BAD, "id"), 0o755);
    write("s.sh", "#!/usr/bin/env id\n");
    fs.chmodSync(bytes("s.sh"), 0o755);
  };
  const onLookalikePath = (script: string, tool: string) =>
    sh(`PATH="$PWD/$bad:$PATH"; export PATH\n${script}`, tool);

  it.each<[string, string, string]>([
    ["env /bin/sh -c id", "env", `"$@" /bin/sh -c id`],
    ["env ./s.sh", "env", `"$@" ./s.sh`],
    ["xargs /bin/sh -c id", "xargs", `"$@" /bin/sh -c id </dev/null`],
  ])("starts nothing: %s", (_case, tool, script) => {
    lookalikePath();
    const result = onLookalikePath(script, tool);
    expect(result.status).toBe(126);
    expect(result.stderr).toContain("environment variable (not UTF-8): 'PATH'");
    expect(result.stderr).not.toContain(SHOWN);
    expect(result.stdout).toBe("");
    expect(fs.existsSync(bytes("ran"))).toBe(false);
  }, 40_000);

  it("env runs a program once the child's PATH is replaced by a clean one", () => {
    lookalikePath();
    const result = onLookalikePath(`"$@" PATH=/usr/bin:/bin id`, "env");
    expect([result.status, result.stderr]).toEqual([0, ""]);
    expect(result.stdout).toMatch(/^uid=/);
    expect(fs.existsSync(bytes("ran"))).toBe(false);
  }, 40_000);

  it("id asks the system's id, not one found on PATH", () => {
    lookalikePath();
    const result = onLookalikePath(`"$@"`, "id");
    expect([result.status, result.stderr]).toEqual([0, ""]);
    expect(result.stdout).toMatch(/^uid=\d+/);
    expect(result.stdout).not.toContain("LOOKALIKE");
    expect(fs.existsSync(bytes("ran"))).toBe(false);
  }, 40_000);

  // Every variable reaches the child re-encoded, and many are read as names:
  // LD_*, BASH_ENV, ENV, PYTHONPATH. So none may be lossy, whatever it is.
  const withVariable = (name: string, script: string, tool: string) =>
    sh(`${name}="$PWD/$bad"; export ${name}\n${script}`, tool);

  it.each<[string, string, string, number]>([
    ["LD_LIBRARY_PATH", "env", `"$@" /bin/sh -c 'echo ran > ran'`, 126],
    ["LD_LIBRARY_PATH", "xargs", `"$@" /bin/sh -c 'echo ran > ran' </dev/null`, 126],
    ["LD_LIBRARY_PATH", "df", `"$@"`, 1],
    ["BASH_ENV", "env", `"$@" /bin/sh -c 'echo ran > ran'`, 126],
    ["OTHER", "env", `"$@" /bin/sh -c 'echo ran > ran'`, 126],
  ])("a lossy %s: %s starts nothing", (name, tool, script, status) => {
    const result = withVariable(name, script, tool);
    expect(result.status).toBe(status);
    expect(result.stderr).toBe(`${tool}: unsupported environment variable (not UTF-8): '${name}'\n`);
    expect(result.stdout).toBe("");
    expect(fs.existsSync(bytes("ran"))).toBe(false);
  }, 40_000);

  it.each<[string, string]>([
    ["-u", `"$@" -u LD_LIBRARY_PATH /bin/echo ran`],
    ["-i", `"$@" -i /bin/echo ran`],
    ["a clean value", `"$@" LD_LIBRARY_PATH= /bin/echo ran`],
  ])("env runs the program after %s", (_case, script) => {
    const result = withVariable("LD_LIBRARY_PATH", script, "env");
    expect([result.status, result.stdout, result.stderr]).toEqual([0, "ran\n", ""]);
  }, 40_000);
});

// ---------------------------------------------------------------------------
// The same rules in process. A real U+FFFD name is refused too, so these need
// no raw bytes and run everywhere.
// ---------------------------------------------------------------------------

const duOpts: DuOptions = {
  all: true, humanReadable: false, si: false, summarize: false, total: false,
  maxDepth: -1, dereference: false, exclude: [], nullTerminated: false,
};
const lsOpts: ListOptions = {
  all: false, almostAll: false, long: false, humanReadable: false, reverse: false,
  sortBySize: false, sortByTime: false, sortByExtension: false, unsorted: false,
  classify: false, onePerLine: false,
};
const diffOpts: DiffOptions = {
  contextLines: 3, format: "normal", ignoreCase: false, ignoreSpaceChange: false,
  ignoreAllSpace: false, ignoreBlankLines: false, brief: false, recursive: true,
};
const xargsOpts = (warn: (message: string) => void): XargsOptions => ({
  nullDelimiter: false, delimiter: null, maxArgs: 1, replaceStr: null,
  verbose: false, noRunIfEmpty: false, warn,
});

describe("walks and lists, in process", () => {
  beforeEach(() => {
    write(BAD, "decoy\n");
    write("ok", "fine\n");
  });

  it("diskUsage skips the entry and says so", () => {
    const refused: string[] = [];
    const entries: Array<{ path: string; sizeBytes: number }> = [];
    diskUsage(dir, { ...duOpts, refuse: (m) => void refused.push(m) }, entries);
    expect(refused).toEqual([expect.stringContaining(SHOWN)]);
    expect(entries.map((e) => e.path)).toEqual([`${dir}/ok`, dir]);
  });

  it("diskUsage throws when nobody asks to be told", () => {
    expect(() => diskUsage(dir, duOpts, [])).toThrow(SHOWN);
  });

  it("listDirectory skips the entry and says so", () => {
    const refused: string[] = [];
    const entries = listDirectory(dir, { ...lsOpts, refuse: (m) => void refused.push(m) });
    expect(refused).toEqual([expect.stringContaining(SHOWN)]);
    expect(entries.map((e) => e.name)).toEqual(["ok"]);
    expect(() => listDirectory(dir, lsOpts)).toThrow(SHOWN);
  });

  it("diffDirectories skips the entry and says so", () => {
    const other = fs.mkdtempSync(path.join(os.tmpdir(), "data-names-b-"));
    try {
      const refused: string[] = [];
      const out = diffDirectories(other, dir, { ...diffOpts, refuse: (m) => void refused.push(m) });
      expect(refused).toEqual([expect.stringContaining(`${dir}/${SHOWN}`)]);
      expect(out).toBe(`Only in ${dir}: ok`);
      expect(() => diffDirectories(dir, other, diffOpts)).toThrow(SHOWN);
    } finally {
      fs.rmSync(other, { recursive: true, force: true });
    }
  });

  it("runXargs runs nothing, even for the items before it", () => {
    let warned = "";
    const result = runXargs(`one ${BAD}`, ["no-such-program"], xargsOpts((m) => void (warned += m)));
    expect(result).toEqual({ output: "", exitCode: 1 });
    expect(warned).toBe(`xargs: unsupported file name (not UTF-8): '${SHOWN}'\n`);
  });

  it("parseHeaderBlock keeps a UTF-8 name, and extraction writes exactly it", () => {
    const data = archive(Buffer.from("caf\u00e9"), "new\n");
    expect(parseHeaderBlock(data.subarray(0, 512))?.name).toBe("caf\u00e9");
    extractArchive(data, dir, {
      preservePermissions: false, keepOldFiles: false, stripComponents: 0, verbose: false, filterFiles: [],
    });
    expect(fs.readFileSync(`${dir}/caf\u00e9`, "utf-8")).toBe("new\n");
  });

  it("listArchive does not drop the high bit of a name", () => {
    expect(listArchive(archive(RAW, "a"))[0].name).toBe(BAD);
  });

  it("extraction refuses it even when it is not among the files asked for", () => {
    const data = archive(RAW, "a");
    expect(() =>
      extractArchive(data, `${dir}/out`, {
        preservePermissions: false, keepOldFiles: false, stripComponents: 0, verbose: false, filterFiles: ["x"],
      }),
    ).toThrow(SHOWN);
    expect(fs.existsSync(`${dir}/out`)).toBe(false);
  });
});

describe("an environment that did not decode", () => {
  it.each<[string, Record<string, string | undefined>, string | null]>([
    ["a value", { A: "a", PATH: `/a/${BAD}:/bin` }, "PATH"],
    ["a name", { [`X${BAD}`]: "1" }, `X${SHOWN}`],
    ["a name with a control character", { "a\x1b": BAD }, "'a'$'\\033'"],
    ["neither", { PATH: "/bin", GONE: undefined }, null],
    ["an empty environment", {}, null],
  ])("%s", (_case, environment, named) => {
    expect(lossyEnvironment(environment)).toBe(
      named === null ? null : `unsupported environment variable (not UTF-8): ${named.startsWith("'") ? named : `'${named}'`}`,
    );
  });

  it.each(["true", "/bin/true", "./true"])("executeCommand does not start %s", (program) => {
    let warned = "";
    const result = executeCommand([program], {
      verbose: false,
      environment: { LD_PRELOAD: BAD },
      warn: (m) => void (warned += m),
    });
    expect(result).toEqual({ stdout: "", exitCode: 126, stop: true });
    expect(warned).toBe("xargs: unsupported environment variable (not UTF-8): 'LD_PRELOAD'\n");
  });

  it("executeCommand hands the program the environment it judged", () => {
    const result = executeCommand(["/bin/sh", "-c", 'printf %s "$ONLY"'], {
      verbose: false,
      environment: { ONLY: "this" },
      warn: () => {},
    });
    expect([result.exitCode, result.stdout]).toEqual([0, "this"]);
  });
});

describe("id takes its group names from the op it is given", () => {
  it("asks it for both, and shows them", () => {
    const asked: string[][] = [];
    const info = getUserInfo({ getgroups: () => [1, 2] }, (args) => {
      asked.push(args);
      return args[0] === "-gn" ? "staff\n" : "staff wheel\n";
    });
    expect(asked).toEqual([["-gn"], ["-Gn"]]);
    expect([info.groupName, info.groupNames]).toEqual(["staff", ["staff", "wheel"]]);
  });

  it("shows numbers when there is no system id", () => {
    const result = invoke(
      (host) =>
        id(host, () => {
          throw new Error("no id");
        }),
      ["-g", "-n"],
    );
    expect([result.status, result.out]).toEqual([0, `${os.userInfo().gid}\n`]);
  });

  it("hands the system id a fixed environment, none of the caller's", () => {
    let handed: unknown;
    systemId(["-gn"], () => true, (_file, _args, environment) => ((handed = environment), "g"));
    expect(handed).toEqual({ LC_ALL: "C" });
  });

  it("the system one is run by an absolute path", () => {
    const ran: string[] = [];
    const found = systemId(["-gn"], (file) => file === "/bin/id", (file) => (ran.push(file), "g"));
    expect([found, ran]).toEqual(["g", ["/bin/id"]]);
    expect(() => systemId([], () => false, () => "")).toThrow("no id command");
  });
});

// ---------------------------------------------------------------------------
// Each tool's `run`, given a fake host.
// ---------------------------------------------------------------------------

/** Run a tool in process and report what it said and how it ended. */
function invoke(
  run: (host: ToolHost) => unknown,
  args: string[],
  given: { env?: Record<string, string>; stdin?: string; file?: Buffer } = {},
) {
  const seen = { out: "", err: "" };
  class Exited extends Error {}
  let status: number | undefined;
  const host = {
    argv: ["node", "tool", ...args],
    platform: "linux",
    env: given.env ?? {},
    cwd: () => dir,
    stdout: { write: (t: string) => (status === undefined && (seen.out += t), true) },
    stderr: { write: (t: string) => void (status === undefined && (seen.err += t)) },
    readDevStdin: () => Buffer.from(given.stdin ?? ""),
    readFile: () => given.file!,
    exitCode: 0,
    exit: (code = 0) => {
      status ??= code;
      throw new Exited();
    },
  };
  try {
    run(host as unknown as ToolHost);
  } catch (err) {
    if (!(err instanceof Exited)) throw err;
  }
  return { ...seen, status: status ?? host.exitCode };
}

describe("each tool reports the refusal and fails", () => {
  beforeEach(() => {
    write(BAD, "decoy\n");
    write("ok", "fine\n");
  });

  it.each<[string, (host: ToolHost) => unknown, string[], number]>([
    ["du", du, ["-a"], 1],
    ["ls", ls, [], 1],
  ])("%s", (name, run, flags, status) => {
    const result = invoke(run, [...flags, dir]);
    expect(result.status).toBe(status);
    expect(result.err).toContain(`${name}: unsupported file name (not UTF-8): '${dir}/${SHOWN}'`);
    expect(result.out).not.toContain(BAD);
  });

  it("diff, whether or not anything else differs", () => {
    const other = fs.mkdtempSync(path.join(os.tmpdir(), "data-names-b-"));
    try {
      fs.writeFileSync(`${other}/ok`, "fine\n");
      const same = invoke(diff, [dir, other]);
      expect([same.status, same.out]).toEqual([2, ""]);
      expect(same.err).toContain(`diff: unsupported file name (not UTF-8): '${dir}/${SHOWN}'`);
    } finally {
      fs.rmSync(other, { recursive: true, force: true });
    }
  });

  it("diff, with nothing refused, still says 0 or 1", () => {
    for (const [name, text] of [["x", "1\n"], ["y", "1\n"], ["z", "2\n"]]) {
      fs.mkdirSync(`${dir}/${name}`);
      fs.writeFileSync(`${dir}/${name}/f`, text);
    }
    expect(invoke(diff, [`${dir}/x`, `${dir}/y`]).status).toBe(0);
    expect(invoke(diff, [`${dir}/x`, `${dir}/z`]).status).toBe(1);
  });

  it("tar -t", () => {
    const listed = invoke(tar, ["-t"], {
      stdin: archive(Buffer.from(BAD), "a").toString("utf-8"),
    });
    expect([listed.status, listed.out]).toEqual([2, ""]);
    expect(listed.err).toBe(`tar: unsupported file name (not UTF-8): '${SHOWN}'\n`);
  });

  it("xargs, from the list file the host reads", () => {
    const result = invoke(xargs, ["-a", "list", "no-such-program"], { file: Buffer.from("caf\xe9\n", "latin1") });
    expect(result.status).toBe(1);
    expect(result.err).toContain(SHOWN);
  });

  it.each<[string, (host: ToolHost) => unknown, string[], number]>([
    ["env", env, ["no-such-program"], 126],
    ["xargs", xargs, ["no-such-program"], 126],
    ["df", df, [], 1],
  ])("%s on a lossy PATH", (name, run, args, status) => {
    const result = invoke(run, args, { env: { PATH: `/a/${BAD}` } });
    expect(result.status).toBe(status);
    expect(result.err).toBe(`${name}: unsupported environment variable (not UTF-8): 'PATH'\n`);
    expect(result.out).toBe("");
  });
});
