/**
 * escaping.test.ts -- no name reaches a terminal as it is (#23067).
 *
 * Messages are always escaped. A listing is escaped where GNU escapes it:
 * `ls` on a terminal, `tar -t`, `xargs -t`, a `diff` header, `wc` for a name
 * holding a newline. `du`, `realpath`, `grep`, `head`, `tail`, `md5sum` and
 * `sha256sum` go further than GNU and quote for a terminal too. A pipe always
 * gets what GNU would write.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { spawnReal } from "./real-cli.js";
import type { ToolHost } from "../src/tool-io.js";
import { run as basename } from "../src/basename.js";
import { run as cat } from "../src/cat.js";
import { formatDfTable } from "../src/df.js";
import { run as diff } from "../src/diff.js";
import { run as env } from "../src/env.js";
import { run as du } from "../src/du.js";
import { run as grep } from "../src/grep.js";
import { run as head } from "../src/head.js";
import { run as md5sum } from "../src/md5sum.js";
import { run as realpath } from "../src/realpath.js";
import { run as sha256sum } from "../src/sha256sum.js";
import { run as tail } from "../src/tail.js";
import { run as ls } from "../src/ls.js";
import { run as mkdir } from "../src/mkdir.js";
import { run as rm } from "../src/rm.js";
import { run as rmdir } from "../src/rmdir.js";
import { run as tar } from "../src/tar.js";
import { run as wc } from "../src/wc.js";
import { executeCommand, run as xargs } from "../src/xargs.js";
import { runAsProgram, runAsTool, type HostProcess } from "../src/node-io.js";

const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;
const script = (tool: string) => fileURLToPath(new URL(`../src/${tool}.ts`, import.meta.url));

/** ESC, BEL, newline, the C1 CSI and RIGHT-TO-LEFT OVERRIDE. */
const HOSTILE = "a\x1b\x07\n\x9b\u202eb";
/** It, as `quoteaf` shows it. */
const QUOTED = "'a'$'\\033\\a\\n\\302\\233\\342\\200\\256''b'";
/** Anything that must not be written to a terminal, newlines aside. */
const RAW = /[\x00-\x09\x0b-\x1f\x7f-\x9f\u202a-\u202e]/;

const posix = process.platform !== "win32";
let dir = "";

beforeAll(() => {
  if (!posix) return;
  dir = fs.mkdtempSync(path.join(os.tmpdir(), "escaping-"));
  fs.mkdirSync(`${dir}/names`);
  fs.writeFileSync(`${dir}/names/${HOSTILE}`, "one\n");
  fs.mkdirSync(`${dir}/other`);
  fs.writeFileSync(`${dir}/other/${HOSTILE}`, "two\n");
  fs.writeFileSync(`${dir}/file`, "x\n");
});
afterAll(() => {
  if (dir) fs.rmSync(dir, { recursive: true, force: true });
});

class Exited extends Error {}

/** Run a tool in this process. */
function invoke(run: (host: ToolHost) => unknown, argv: string[], terminal = false) {
  let out = "";
  let err = "";
  const host = {
    argv,
    cwd: () => dir,
    platform: process.platform,
    env: {},
    stdout: { write: (text: string) => ((out += text), true), isTTY: terminal },
    stderr: { write: (text: string) => void (err += text) },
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

/** Start the real program in the scratch directory. One program start each. */
const real = (tool: string, ...words: string[]) => {
  const got = spawnReal(process.execPath, ["--import", TSX, script(tool), ...words], {
    cwd: dir,
    encoding: "utf-8",
    timeout: 30_000,
  });
  return { code: got.status, out: got.stdout, err: got.stderr };
};

describe.skipIf(!posix)("a name in a message is quoted", () => {
  // Every tool that takes a file to read.
  it.each([
    "cat", "comm", "cut", "expand", "fold", "grep", "head", "join", "md5sum",
    "nl", "paste", "rev", "sha256sum", "sort", "tail", "uniq", "wc", "cmp",
    "diff", "du", "ls", "realpath", "rm", "rmdir", "touch", "tee", "cp", "mv",
    "ln", "chmod", "chown", "split", "tar", "mkdir",
  ])("by %s", (tool) => {
    // The hostile name comes first: a tool may name only the directory part.
    const missing = `${HOSTILE}/x`;
    const words: Record<string, string[]> = {
      comm: [missing, missing],
      cut: ["-c1", missing],
      grep: ["x", missing],
      join: [missing, missing],
      cmp: [missing, "file"],
      diff: [missing, "file"],
      realpath: ["-e", missing],
      touch: [missing],
      tee: [missing],
      cp: [missing, "there"],
      mv: [missing, "there"],
      ln: [missing, "no/link"],
      chmod: ["644", missing],
      chown: [String(process.getuid!()), missing],
      tar: ["-tf", missing],
      mkdir: [missing],
      rmdir: [missing],
    };
    const got = real(tool, ...(words[tool] ?? [missing]));
    expect(got.code, got.err).not.toBe(0);
    expect(got.err).not.toMatch(RAW);
    expect(got.err.trimEnd().split("\n"), got.err).toHaveLength(1);
    // `'a'$'...''b/x'`, or the directory alone where only that is named.
    expect(got.err).toContain("$'\\033\\a\\n\\302\\233\\342\\200\\256''b");
  }, 40_000);

  it.each<[string, (host: ToolHost) => unknown, string[], string]>([
    ["cat", cat, ["cat", `no/${HOSTILE}`], `cat: 'no/a'${QUOTED.slice(3)}: No such file or directory\n`],
    ["grep", grep, ["grep", "x", "."], "grep: .: Is a directory\n"],
    ["basename", basename, ["basename", "a", "b", HOSTILE], `basename: extra operand ${QUOTED}\n`],
    ["env -C", env, ["env", "-C", HOSTILE, "true"], `env: cannot change directory to ${QUOTED}: No such file or directory\n`],
  ])("%s, injected", (_, run, words, err) => {
    // The first word is the program's name, which the parser reads.
    expect(invoke(run, words).err).toBe(err);
  });

  it("by mkdir, rm and rmdir, injected", () => {
    const missing = `${dir}/none/${HOSTILE}`;
    const shown = `'${dir}/none/a'${QUOTED.slice(3)}: No such file or directory\n`;
    expect(invoke(mkdir, ["mkdir", missing]).err).toBe(`mkdir: cannot create directory ${shown}`);
    expect(invoke(rm, ["rm", missing]).err).toBe(`rm: cannot remove ${shown}`);
    expect(invoke(rmdir, ["rmdir", missing]).err).toBe(`rmdir: failed to remove ${shown}`);
  });

  it("an option that echoes a word is escaped by the parser", () => {
    const got = invoke(cat, ["cat", `--${HOSTILE}`]);
    expect(got.code).toBe(1);
    expect(got.err).not.toMatch(RAW);
    expect(got.err.trimEnd()).not.toContain("\n");
  });
});

describe.skipIf(!posix)("xargs -a a file that cannot be read", () => {
  const forged = "n\x1b\nFORGED: z";
  const said = "xargs: 'n'$'\\033\\n''FORGED: z': No such file or directory\n";

  it("is one escaped line, injected", () => {
    const host = {
      argv: ["xargs", "-a", forged, "true"],
      stderr: { write: (text: string) => void (err += text) },
      readFile: (file: string) => fs.readFileSync(path.resolve(dir, file)),
      exit: (status?: number) => {
        code = status;
        throw new Exited();
      },
    };
    let err = "";
    let code: number | undefined;
    expect(() => xargs(host as unknown as ToolHost)).toThrow(Exited);
    expect([code, err]).toEqual([1, said]);
  });

  it("is one escaped line, as a program", () => {
    expect(real("xargs", "-a", forged, "true")).toEqual({ code: 1, out: "", err: said });
  }, 40_000);

  it("may be a directory", () => {
    expect(real("xargs", "-a", ".", "true")).toEqual({ code: 1, out: "", err: "xargs: .: Is a directory\n" });
  }, 40_000);
});

describe("a throw that no tool caught", () => {
  const url = import.meta.url;
  const self = fileURLToPath(url);
  const thrown = () => new Error("bad \x1b[2J\nFORGED: z");
  const line = "escaping.test: bad \\x1b[2J\\x0aFORGED: z\n";

  const fake = () => {
    const written: string[] = [];
    const stream = { write: () => true, on: () => {}, once: () => {} };
    const host = {
      argv: ["node", self],
      platform: process.platform,
      env: {},
      cwd: () => dir,
      stdout: stream,
      stderr: { write: (text: string) => void written.push(text) },
      stdin: {},
      exitCode: undefined as number | undefined,
      on: () => {},
      exit: (): never => {
        throw new Exited();
      },
    };
    return { host: host as unknown as HostProcess & typeof host, written };
  };

  it("is one escaped line and status 1 from runAsTool", () => {
    const { host, written } = fake();
    runAsTool(url, () => {
      throw thrown();
    }, host);
    expect([written, host.exitCode]).toEqual([[line], 1]);
  });

  it("is the same from runAsProgram", () => {
    const { host, written } = fake();
    runAsProgram(url, () => {
      throw thrown();
    }, host);
    expect([written, host.exitCode]).toEqual([[line], 1]);
  });

  it("is the same when an async tool rejects", async () => {
    const { host, written } = fake();
    runAsTool(url, async () => {
      throw thrown();
    }, host);
    await new Promise((done) => setImmediate(done));
    expect([written, host.exitCode]).toEqual([[line], 1]);
  });

  it("names the path of a system error", () => {
    const { host, written } = fake();
    runAsTool(url, () => fs.readFileSync("/no/a\nb"), host);
    expect(written).toEqual(["escaping.test: '/no/a'$'\\n''b': No such file or directory\n"]);
  });

  it("is not what exit throws: that gets out as it was", () => {
    const { host, written } = fake();
    expect(() => runAsTool(url, (tool) => tool.exit(3), host)).toThrow(Exited);
    expect([written, host.exitCode]).toEqual([[], undefined]);
  });

  it("is what is thrown after an exit was caught by the tool", () => {
    const { host, written } = fake();
    runAsTool(url, (tool) => {
      try {
        tool.exit(0);
      } catch {
        throw thrown();
      }
    }, host);
    expect(written).toEqual([line]);
  });
});

describe.skipIf(!posix)("env -C", () => {
  it("injected: a file is not a directory, and a file without x is not run", () => {
    expect(invoke(env, ["env", "-C", `${dir}/file`, "true"])).toMatchObject({
      code: 125,
      err: `env: cannot change directory to '${dir}/file': Not a directory\n`,
    });
    expect(invoke(env, ["env", `${dir}/file`])).toMatchObject({
      code: 126,
      err: `env: '${dir}/file': Permission denied\n`,
    });
  });

  it.each([
    ["/nonexistent-23067", "No such file or directory"],
    ["file", "Not a directory"],
  ])("%s: blames the directory, with 125", (where, why) => {
    expect(real("env", "-C", where, "true")).toEqual({
      code: 125,
      out: "",
      err: `env: cannot change directory to '${where}': ${why}\n`,
    });
  }, 40_000);

  it("says why a program could not be run", () => {
    expect(real("env", "./file")).toEqual({ code: 126, out: "", err: "env: './file': Permission denied\n" });
  }, 40_000);

  it("prints the environment as it is, as GNU does", () => {
    expect(real("env", "-i", `V=${HOSTILE}`).out).toBe(`V=${HOSTILE}\n`);
  }, 40_000);
});

describe.skipIf(!posix || process.getuid?.() === 0)("a file that may not be read", () => {
  it("is not reported as missing by grep", () => {
    fs.writeFileSync(`${dir}/locked`, "x", { mode: 0 });
    expect(real("grep", "x", "locked")).toMatchObject({ code: 2, err: "grep: locked: Permission denied\n" });
  }, 40_000);
});

describe.skipIf(!posix)("listings", () => {
  it("ls quotes names for a terminal", () => {
    expect(invoke(ls, ["ls", "-1", `${dir}/names`], true).out).toBe(`${QUOTED}\n`);
    expect(invoke(ls, ["ls", "-l", `${dir}/names`], true).out.endsWith(` ${QUOTED}\n`)).toBe(true);
  });

  it("ls writes them as they are to anything else", () => {
    expect(invoke(ls, ["ls", "-1", `${dir}/names`]).out).toBe(`${HOSTILE}\n`);
  });

  it("ls quotes a directory heading for a terminal", () => {
    fs.mkdirSync(`${dir}/a:b`);
    const got = invoke(ls, ["ls", `${dir}/a:b`, `${dir}/names`], true);
    expect(got.out).toContain(`'${dir}/a:b':\n`);
    fs.rmdirSync(`${dir}/a:b`);
  });

  it("ls, piped, as a program", () => {
    expect(real("ls", "-1", "names").out).toBe(`${HOSTILE}\n`);
  }, 40_000);

  it("tar -c -v, -t and -tv escape, terminal or not", () => {
    // `-c` refuses a name outside ASCII, so this one has the ASCII controls.
    fs.mkdirSync(`${dir}/plain`);
    fs.writeFileSync(`${dir}/plain/a\x1b\x07\nb`, "");
    const shown = "plain/\nplain/a\\033\\a\\nb\n";
    const made = real("tar", "-cvf", "t.tar", "plain");
    expect([made.code, made.err]).toEqual([0, shown]);
    expect(invoke(tar, ["tar", "-tf", `${dir}/t.tar`]).out).toBe(shown);
    expect(invoke(tar, ["tar", "-tvf", `${dir}/t.tar`]).out).toContain(" plain/a\\033\\a\\nb\n");
  }, 40_000);

  it("wc quotes a name only when it holds a newline", () => {
    expect(invoke(wc, ["wc", "-l", `${dir}/names/${HOSTILE}`]).out).toContain("$'\\033");
    fs.writeFileSync(`${dir}/e\x1b`, "");
    expect(invoke(wc, ["wc", "-l", `${dir}/e\x1b`]).out).toBe(`0 ${dir}/e\x1b\n`);
    fs.unlinkSync(`${dir}/e\x1b`);
  });

  it("diff quotes its headers", () => {
    const got = invoke(diff, ["diff", "-u", `${dir}/names/${HOSTILE}`, `${dir}/other/${HOSTILE}`]);
    expect(got.out).toContain(`--- "${dir}/names/a\\033\\a\\n\\302\\233\\342\\200\\256b"\n`);
    expect(got.out).toContain(`+++ "${dir}/other/`);
  });

  it("xargs -t quotes each word of the command", () => {
    let said = "";
    executeCommand(["/bin/true", HOSTILE, "a b", "a:b"], {
      verbose: true,
      inheritOutput: false,
      environment: {},
      warn: (message) => void (said += message),
    });
    expect(said).toBe(`/bin/true ${QUOTED} 'a b' a:b\n`);
  });

  // GNU writes these raw even to a terminal; here only a pipe gets that.
  describe("for a terminal only", () => {
    const named = () => `${dir}/names/${HOSTILE}`;
    const shown = () => `'${dir}/names/a'${QUOTED.slice(3)}`;
    // The name as it is, and as a terminal sees it, in each tool's output.
    const both = (run: (host: ToolHost) => unknown, words: () => string[]) => [
      invoke(run, words(), true).out,
      invoke(run, words()).out,
    ];

    it("du", () => {
      const [tty, pipe] = both(du, () => ["du", "-a", `${dir}/names`]);
      expect(tty).toContain(`\t${shown()}\n`);
      expect(pipe).toContain(`\t${named()}\n`);
    });

    it("realpath, with and without -z", () => {
      expect(both(realpath, () => ["realpath", "-s", named()])).toEqual([`${shown()}\n`, `${named()}\n`]);
      expect(both(realpath, () => ["realpath", "-s", "-z", named()])).toEqual([`${shown()}\0`, `${named()}\0`]);
    });

    it("grep before a match, with -c, -l and -L", () => {
      const words = (...flags: string[]) => () => ["grep", ...flags, "one", named(), `${dir}/file`];
      expect(both(grep, words())).toEqual([`${shown()}:one\n`, `${named()}:one\n`]);
      const [tty, pipe] = both(grep, words("-c"));
      expect(tty.startsWith(`${shown()}:1\n`)).toBe(true);
      expect(pipe.startsWith(`${named()}:1\n`)).toBe(true);
      expect(both(grep, words("-l"))).toEqual([`${shown()}\n`, `${named()}\n`]);
      expect(both(grep, () => ["grep", "-L", "two", named()])).toEqual([`${shown()}\n`, `${named()}\n`]);
    });

    it.each([
      ["head", head],
      ["tail", tail],
    ])("%s headers", (tool, run) => {
      expect(both(run, () => [tool, "-v", named()])).toEqual([
        `==> ${shown()} <==\none\n`,
        `==> ${named()} <==\none\n`,
      ]);
    });

    it.each([
      ["md5sum", md5sum, 32],
      ["sha256sum", sha256sum, 64],
    ])("%s name column", (tool, run, width) => {
      const [tty, pipe] = both(run, () => [tool, named()]);
      expect(tty.slice(width)).toBe(`  ${shown()}\n`);
      // To a pipe, GNU's own form: a leading backslash, and the newline as \n.
      expect(pipe[0]).toBe("\\");
      expect(pipe.slice(width + 1)).toBe(`  ${named().replace("\n", "\\n")}\n`);
      const [zeroTty, zeroPipe] = both(run, () => [tool, "-z", named()]);
      expect(zeroTty.slice(width)).toBe(`  ${shown()}\0`);
      expect(zeroPipe.slice(width)).toBe(`  ${named()}\0`);
    });

    it("leaves a plain name alone on a terminal", () => {
      const [tty, pipe] = both(md5sum, () => ["md5sum", `${dir}/file`]);
      expect(tty).toBe(pipe);
    });
  });

  it("df shows controls in a mount point as ?", () => {
    const table = formatDfTable([
      { filesystem: "d\x1b", size: "1", used: "1", available: "1", usePercent: "1%", mountedOn: `/m\u202e\n` },
    ]);
    expect(table).toContain("d? ");
    expect(table.trimEnd().endsWith("/m??")).toBe(true);
  });

  // File contents are data: `cat` writes what is there.
  it("cat does not escape contents", () => {
    fs.writeFileSync(`${dir}/raw`, "\x1b[2J\x07\n");
    expect(real("cat", "raw").out).toBe("\x1b[2J\x07\n");
  }, 40_000);
});
