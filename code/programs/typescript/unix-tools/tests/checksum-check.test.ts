/**
 * checksum-check.test.ts -- what `md5sum -c` / `sha256sum -c` say and open
 * (#24004).
 *
 *   1. An entry named `-` is standard input, never the file `./-`.
 *   2. The GNU summary warnings, and `FAILED open or read`.
 *   3. Names are bytes: no other file is ever opened in place of the one the
 *      list names.
 *
 * Each case runs in-process with a fake host, then as a real program, and,
 * where GNU coreutils is installed, is compared with it.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { spawnSync } from "node:child_process";
import * as crypto from "node:crypto";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import type { ToolHost } from "../src/tool-io.js";
import { run as md5sum } from "../src/md5sum.js";
import { run as sha256sum } from "../src/sha256sum.js";
import { sameAsStdin } from "../src/node-io.js";

const root = fileURLToPath(new URL("..", import.meta.url));

/** Stands for the process ending: thrown by the fake `exit`. */
class Exited extends Error {}

/** A directory, to the fake reader. */
const DIRECTORY = null;

/**
 * The fake filesystem, keyed by each name's bytes (one character per byte), so
 * a case names files relatively without moving the test process anywhere. The
 * same names are written to disk for the real programs.
 */
const FILES = new Map<string, string | null>([
  ["plain", "x\n"],
  ["./-", "x\n"],
  ["dir", DIRECTORY],
  ["caf\xe9", "real\n"],
  [Buffer.from("caf\uFFFD").toString("latin1"), "x\n"],
  [Buffer.from("héllo").toString("latin1"), "x\n"],
]);

/** Run a tool on a fake process. Like a pipe, its standard input is used up by
 * the first read. `stdin` of null is one that cannot be read at all.
 */
function invoke(
  run: (host: ToolHost) => void,
  args: string[],
  stdin: string | Buffer | null = "",
  platform = "linux",
  lists: Record<string, string> = {},
  // A link to standard input, which only identity can see through.
  isStandardInput: ToolHost["isStandardInput"] = (name) => (name === "alias" ? "yes" : "no"),
) {
  let out = "";
  let err = "";
  let rest = stdin === null ? null : Buffer.from(stdin);
  const host = {
    argv: ["node", "tool", ...args],
    platform,
    stdout: { write: (chunk: string) => ((out += chunk), true) },
    stderr: { write: (chunk: string) => (err += chunk) },
    readStdin: () => {
      if (rest === null) throw new Error("EISDIR: illegal operation on a directory");
      const all = rest;
      rest = Buffer.alloc(0);
      return all;
    },
    readFile: (name: string | Buffer) => {
      const key = Buffer.from(name).toString("latin1");
      const found = key in lists ? lists[key] : FILES.get(key);
      if (found === undefined) throw Object.assign(new Error("fake"), { code: "ENOENT" });
      if (found === DIRECTORY) throw Object.assign(new Error("fake"), { code: "EISDIR" });
      return Buffer.from(found);
    },
    isStandardInput,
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

/** Start the real program, ours or the system's. */
function spawn(command: string, args: string[], cwd: string, input: string | Buffer) {
  const got = spawnSync(command, args, { cwd, input, encoding: "utf-8", env: { ...process.env, LC_ALL: "C" } });
  return { code: got.status, out: got.stdout, err: got.stderr };
}

function cli(tool: string, args: string[], cwd: string, input: string | Buffer = "") {
  const tsx = path.join(root, "node_modules", "tsx", "dist", "cli.mjs");
  return spawn(process.execPath, [tsx, path.join(root, "src", `${tool}.ts`), ...args], cwd, input);
}

const hasGnu = (tool: string) =>
  spawnSync(tool, ["--version"], { encoding: "utf-8" }).stdout?.includes("GNU coreutils") ?? false;

/** A name given byte by byte: `bytes("caf", 0xe9)`. */
const bytes = (...parts: Array<string | number>) =>
  Buffer.concat(parts.map((p) => (typeof p === "string" ? Buffer.from(p) : Buffer.from([p]))));

describe.each([
  ["md5sum", md5sum, "md5", "MD5"],
  ["sha256sum", sha256sum, "sha256", "SHA256"],
] as const)("%s -c", (tool, run, algorithm, label) => {
  const digest = (text: string) => crypto.createHash(algorithm).update(text).digest("hex");
  const sum = digest("x\n");
  const zero = "0".repeat(sum.length);
  const warning = (text: string) => `${tool}: WARNING: ${text}\n`;
  const nothing = `${tool}: 'standard input': no properly formatted checksum lines found\n`;

  const LISTS = { "dash.list": `${sum}  -\n`, "two.list": `${sum}  -\n${sum}  -\n` };
  const check = (args: string[], stdin: string | Buffer | null = "", platform = "linux") =>
    invoke(run, args, stdin, platform, LISTS);

  let tmp: string;
  beforeAll(() => {
    tmp = fs.mkdtempSync(path.join(os.tmpdir(), "checksum-check-"));
    // nobody (the second test run) must be able to look in here too.
    fs.chmodSync(tmp, 0o755);
    // `./-` is the planted file: it matches the lists' digest, so reading it
    // in place of standard input would say OK.
    for (const [name, text] of [...FILES, ...Object.entries(LISTS)]) {
      const at = Buffer.concat([Buffer.from(`${tmp}/`), Buffer.from(name, "latin1")]);
      if (text === DIRECTORY) fs.mkdirSync(at);
      else fs.writeFileSync(at, text);
    }
  });
  afterAll(() => {
    fs.rmSync(tmp, { recursive: true, force: true });
  });

  describe("an entry named -", () => {
    it("is standard input", () => {
      expect(check(["-c", "dash.list"], "x\n")).toEqual({ code: 0, out: "-: OK\n", err: "" });
    });

    it("never takes the file ./- for it", () => {
      expect(check(["-c", "dash.list"], "other\n")).toEqual({
        code: 1,
        out: "-: FAILED\n",
        err: warning("1 computed checksum did NOT match"),
      });
    });

    it("finds nothing left the second time", () => {
      expect(check(["-c", "two.list"], "x\n").out).toBe("-: OK\n-: FAILED\n");
    });

    it("is unreadable, not ./-, when standard input cannot be read", () => {
      const got = check(["-c", "dash.list"], null);
      expect(got.code).toBe(1);
      expect(got.out).toBe("-: FAILED open or read\n");
      expect(got.err).toBe(
        `${tool}: -: EISDIR: illegal operation on a directory\n` + warning("1 listed file could not be read"),
      );
    });

    it.each([[["-c"]], [["-c", "-"]]])("is a bad line in a list from standard input (%j)", (args) => {
      expect(invoke(run, args, `${sum}  -\n`)).toEqual({ code: 1, out: "", err: nothing });
      expect(invoke(run, args, `${sum}  -\n${sum}  plain\n`)).toEqual({
        code: 0,
        out: "plain: OK\n",
        err: warning("1 line is improperly formatted"),
      });
    });

    // A pipe read as the list is used up, so `-` would hash nothing at all,
    // and a line holding the digest of nothing would say OK.
    it.each(["/dev/stdin", "/dev/fd/0", "/proc/self/fd/0", "alias"])(
      "is a bad line in a list read from standard input as %s",
      (spelling) => {
        fs.rmSync(path.join(tmp, "alias"), { force: true });
        fs.symlinkSync("/dev/stdin", path.join(tmp, "alias"));
        const tsx = path.join(root, "node_modules", "tsx", "dist", "cli.mjs");
        const script = path.join(root, "src", `${tool}.ts`);
        const got = spawn(
          "sh",
          ["-c", 'cat | "$0" "$@"', process.execPath, tsx, script, "-c", spelling],
          tmp,
          `${digest("")}  -\n`,
        );
        expect(got).toEqual({
          code: 1,
          out: "",
          err: `${tool}: ${spelling}: no properly formatted checksum lines found\n`,
        });
      },
    );

    it("is a bad line when only identity shows the list is standard input", () => {
      expect(invoke(run, ["-c", "alias"], "", "linux", { alias: `${digest("")}  -\n` })).toEqual({
        code: 1,
        out: "",
        err: `${tool}: alias: no properly formatted checksum lines found\n`,
      });
    });

    it("has nothing to read in any list after one read from standard input", () => {
      const got = check(["-c", "-", "dash.list"], `${sum}  plain\n`);
      expect(got).toMatchObject({ code: 1, out: "plain: OK\n" });
      expect(got.err).toContain("dash.list: no properly formatted checksum lines found");
    });

    it("may still be asked for as ./-", () => {
      expect(invoke(run, ["-c"], `${sum}  ./-\n`)).toEqual({ code: 0, out: "./-: OK\n", err: "" });
    });

    // `fstat(0)` fails, so nothing can say whether a named list is standard
    // input. That is not "it is" (a bad line, which passes without --strict):
    // the entry was not checked, and the run must say so and fail.
    describe("when standard input cannot be identified", () => {
      const ops = {
        stat: () => ({ dev: 1n, ino: 2n }),
        input: (): never => {
          throw new Error("EBADF");
        },
      };
      const blind = (args: string[], lists: Record<string, string>) =>
        invoke(run, args, "x\n", "linux", lists, (name) => sameAsStdin(name, ops));
      const why = `${tool}: -: cannot tell whether the list is standard input\n`;
      const unread = warning("1 listed file could not be read");
      const mixed = { "mixed.list": `${sum}  -\n${sum}  plain\n` };

      it("cannot read a - entry, and fails without --strict", () => {
        expect(blind(["-c", "mixed.list"], mixed)).toEqual({
          code: 1,
          out: "-: FAILED open or read\nplain: OK\n",
          err: why + unread,
        });
      });

      it("is not silent about it under --status", () => {
        expect(blind(["-c", "--status", "mixed.list"], mixed)).toEqual({ code: 1, out: "", err: why });
      });

      it("still cannot in a later list that could be identified", () => {
        const got = invoke(run, ["-c", "a.list", "dash.list"], "x\n", "linux",
          { ...LISTS, "a.list": `${sum}  plain\n` }, (name) => (name === "a.list" ? "unknown" : "no"));
        expect(got).toEqual({ code: 1, out: "plain: OK\n-: FAILED open or read\n", err: why + unread });
      });

      it.each([[["-c"]], [["-c", "/dev/stdin"]]])("still knows the usual spellings (%j)", (args) => {
        const list = `${sum}  -\n${sum}  plain\n`;
        const got = invoke(run, args, list, "linux", { "/dev/stdin": list }, () => "unknown");
        expect(got).toEqual({ code: 0, out: "plain: OK\n", err: warning("1 line is improperly formatted") });
      });
    });

    // One program per test, so that a busy machine cannot run one out of time.
    it("never takes ./- for it in the real program", () => {
      expect(cli(tool, ["-c", "dash.list"], tmp, "other\n")).toMatchObject({ code: 1, out: "-: FAILED\n" });
    });

    it("reads standard input for it in the real program", () => {
      expect(cli(tool, ["-c", "dash.list"], tmp, "x\n")).toEqual({ code: 0, out: "-: OK\n", err: "" });
    });

    it("refuses it in a piped list in the real program", () => {
      expect(cli(tool, ["-c"], tmp, `${sum}  -\n`)).toEqual({ code: 1, out: "", err: nothing });
    });
  });

  describe("summary warnings", () => {
    const mixed = () =>
      [`${zero}  plain`, `${zero}  plain`, `${sum}  gone`, `${sum}  gone2`, "junk", "junk2", ""].join("\n");
    const missing = (name: string) => `${tool}: ${name}: No such file or directory\n`;

    it("counts bad lines, unreadable files and mismatches, in that order", () => {
      expect(invoke(run, ["-c"], mixed())).toEqual({
        code: 1,
        out: "plain: FAILED\nplain: FAILED\ngone: FAILED open or read\ngone2: FAILED open or read\n",
        err:
          missing("gone") +
          missing("gone2") +
          warning("2 lines are improperly formatted") +
          warning("2 listed files could not be read") +
          warning("2 computed checksums did NOT match"),
      });
    });

    it("says it in the singular for one", () => {
      expect(invoke(run, ["-c", "--quiet"], `${zero}  plain\n${sum}  gone\njunk\n`)).toEqual({
        code: 1,
        out: "plain: FAILED\ngone: FAILED open or read\n",
        err:
          missing("gone") +
          warning("1 line is improperly formatted") +
          warning("1 listed file could not be read") +
          warning("1 computed checksum did NOT match"),
      });
    });

    it("are not given under --status, but the read error is", () => {
      expect(invoke(run, ["-c", "--status"], mixed())).toEqual({
        code: 1,
        out: "",
        err: missing("gone") + missing("gone2"),
      });
    });

    it("counts a line of spaces as a bad line, but not an empty one", () => {
      expect(invoke(run, ["-c"], `\n${sum}  plain\r\n\r\n   \n`)).toEqual({
        code: 0,
        out: "plain: OK\n",
        err: warning("1 line is improperly formatted"),
      });
    });

    it("says why a file could not be read", () => {
      expect(invoke(run, ["-c"], `${sum}  dir\n`).err).toBe(
        `${tool}: dir: Is a directory\n` + warning("1 listed file could not be read"),
      );
    });

    it("comes from the real program too", () => {
      expect(cli(tool, ["-c"], tmp, mixed())).toEqual(invoke(run, ["-c"], mixed()));
    });
  });

  describe("names are bytes", () => {
    // `caf\xe9` is Latin-1, not UTF-8. Decoded as UTF-8 it turns into
    // `caf<U+FFFD>`, a different and perfectly legal name.
    const latin1 = bytes("caf", 0xe9);
    const line = (name: Buffer | string, hash = sum) =>
      Buffer.concat([Buffer.from(`${hash}  `), Buffer.from(name), Buffer.from("\n")]);

    it("opens the file the bytes name, not the substitute", () => {
      expect(invoke(run, ["-c"], line(latin1, digest("real\n")))).toEqual({
        code: 0,
        out: "\\caf\\xe9: OK\n",
        err: "",
      });
      expect(invoke(run, ["-c"], line(latin1))).toMatchObject({ code: 1, out: "\\caf\\xe9: FAILED\n" });
    });

    it("says the bytes, escaped, when the file is not there", () => {
      const got = invoke(run, ["-c"], line(bytes("no", 0xff, 0x1b)));
      expect(got.out).toBe("\\no\\xff\\x1b: FAILED open or read\n");
      expect(got.err).toContain(`${tool}: no\\xff\\x1b: No such file or directory\n`);
    });

    it("leaves a UTF-8 name as it is", () => {
      expect(invoke(run, ["-c"], line("héllo"))).toEqual({ code: 0, out: "héllo: OK\n", err: "" });
    });

    it("quotes a bad line without losing its bytes", () => {
      const list = Buffer.concat([bytes("junk", 0xff, "\n"), bytes("junké\n"), line("plain")]);
      const bad = (shown: string) => `${tool}: ${shown}: improperly formatted ${label} checksum line\n`;
      expect(invoke(run, ["-c", "-w"], list).err).toBe(
        bad("junk\\xff") + bad("junké") + warning("2 lines are improperly formatted"),
      );
    });

    it("does not cut a name off at a NUL", () => {
      const got = invoke(run, ["-c"], `${sum}  plain\0junk\n`);
      expect(got).toMatchObject({ code: 1, out: "\\plain\\x00junk: FAILED open or read\n" });
    });

    // Windows file names are UTF-16: a name that is not UTF-8 has no faithful
    // spelling there, so it is refused and never opened.
    it("refuses a name that is not UTF-8 where paths cannot be bytes", () => {
      const got = invoke(run, ["-c"], line(latin1, digest("real\n")), "win32");
      expect(got).toEqual({
        code: 1,
        out: "\\caf\\xe9: FAILED open or read\n",
        err: `${tool}: caf\\xe9: name is not valid UTF-8\n` + warning("1 listed file could not be read"),
      });
    });

    it("opens those bytes in the real program", () => {
      expect(cli(tool, ["-c"], tmp, line(latin1, digest("real\n")))).toEqual({
        code: 0,
        out: "\\caf\\xe9: OK\n",
        err: "",
      });
    });

    it("does not open the substitute in the real program", () => {
      expect(cli(tool, ["-c"], tmp, line(latin1))).toMatchObject({ code: 1, out: "\\caf\\xe9: FAILED\n" });
    });
  });

  // The same lists through GNU, where it is installed. Names GNU would quote
  // differently in a message are kept out: the comparison is exact.
  describe.skipIf(!hasGnu(tool))("agrees with GNU", () => {
    const cases: Array<[string, string[], string, string]> = [
      ["- from a file, matching", ["-c", "dash.list"], "x\n", ""],
      ["- from a file, not matching", ["-c", "dash.list"], "other\n", ""],
      ["- twice", ["-c", "two.list"], "x\n", ""],
      ["only - in a piped list", ["-c"], "", "-"],
      ["- in a list named -", ["-c", "-"], "", "-,plain"],
      ["every warning", ["-c"], "", "plain!,gone,junk"],
      ["plural warnings", ["-c"], "", "plain!,plain!,gone,gone2,junk,junk2"],
      ["--status", ["-c", "--status"], "", "plain!,gone,junk"],
      ["--quiet", ["-c", "--quiet"], "", "plain,plain!,junk"],
      ["no good line", ["-c"], "", "junk"],
      ["--strict", ["-c", "--strict"], "", "plain,junk"],
    ];
    it.each(cases)("%s", (_, args, input, spec) => {
      const list = spec
        .split(",")
        .filter(Boolean)
        .map((word) => {
          if (word.startsWith("junk")) return `${word}\n`;
          return `${word.endsWith("!") ? zero : sum}  ${word.replace("!", "")}\n`;
        })
        .join("");
      const stdin = input || list;
      expect(check(args, stdin)).toEqual(spawn(tool, args, tmp, stdin));
    });
  });
});
