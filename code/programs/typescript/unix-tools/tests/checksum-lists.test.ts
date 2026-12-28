/**
 * checksum-lists.test.ts -- `md5sum` / `sha256sum` lists (#23998, #23067).
 *
 * A checksum list is read back by a program and read by a person, and both the
 * list and the names in it may come from someone else. So: comment lines are
 * not errors, no control character from a list or a name reaches the terminal
 * through `-c`, and a name with a newline or a backslash is written the way GNU
 * writes it, so that `-c` can read it again.
 *
 * Each case runs in-process with a fake host, and again as a real program.
 */

import { afterAll, beforeAll, describe, expect, it } from "vitest";
import { spawnReal } from "./real-cli.js";
import * as crypto from "node:crypto";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import type { ToolHost } from "../src/tool-io.js";
import { run as md5sum } from "../src/md5sum.js";
import { run as sha256sum } from "../src/sha256sum.js";

const root = fileURLToPath(new URL("..", import.meta.url));

/** Stands for the process ending: thrown by the fake `exit`. */
class Exited extends Error {}

/** Run a tool on a fake process and report what it did. */
function invoke(run: (host: ToolHost) => void, args: string[], stdin = "") {
  let out = "";
  let err = "";
  const host = {
    argv: ["node", "tool", ...args],
    platform: "linux",
    stdout: { write: (chunk: string) => ((out += chunk), true) },
    stderr: { write: (chunk: string) => (err += chunk) },
    readStdin: () => Buffer.from(stdin),
    readFile: (name: string | Buffer) => fs.readFileSync(name),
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

/** Start the real program. */
function cli(tool: string, args: string[], cwd: string, input = "") {
  const tsx = path.join(root, "node_modules", "tsx", "dist", "cli.mjs");
  const got = spawnReal(process.execPath, [tsx, path.join(root, "src", `${tool}.ts`), ...args], {
    cwd,
    input,
    encoding: "utf-8",
  });
  return { code: got.status, out: got.stdout, err: got.stderr };
}

/** Each file holds "x\n", so every good line carries the same digest. */
const BODY = "x\n";

describe.each([
  ["md5sum", md5sum, "md5", "MD5"],
  ["sha256sum", sha256sum, "sha256", "SHA256"],
] as const)("%s lists", (tool, run, algorithm, label) => {
  const sum = crypto.createHash(algorithm).update(BODY).digest("hex");
  const zero = "0".repeat(sum.length);

  // Real names, relative to a scratch directory the tools are run from.
  let tmp: string;
  beforeAll(() => {
    tmp = fs.mkdtempSync(path.join(os.tmpdir(), "checksum-lists-"));
    for (const name of ["plain", "a\nb", "c\\d", "e\rf", "g\x1bh", "i\u2028j"]) {
      fs.writeFileSync(path.join(tmp, name), BODY);
    }
  });
  afterAll(() => fs.rmSync(tmp, { recursive: true, force: true }));

  /** The absolute path of a fixture. `tmp` itself needs no escaping. */
  const at = (name: string) => `${tmp}/${name}`;
  const bad = (line: string) => `${tool}: ${line}: improperly formatted ${label} checksum line\n`;
  const oneBad = `${tool}: WARNING: 1 line is improperly formatted\n`;
  const nothing = `${tool}: 'standard input': no properly formatted checksum lines found\n`;

  describe("comment lines", () => {
    const list = () => `# made by hand\n#${sum}  ${at("absent")}\n${sum}  ${at("plain")}\n#\n`;

    it("are skipped, even under --strict and -w", () => {
      expect(invoke(run, ["-c", "--strict", "-w"], list())).toEqual({
        code: 0,
        out: `${at("plain")}: OK\n`,
        err: "",
      });
    });

    it("start in the first column only, as in GNU", () => {
      const got = invoke(run, ["-c", "--strict", "-w"], `  # no\n${sum}  ${at("plain")}\n`);
      expect(got).toMatchObject({ code: 1, err: bad("  # no") + oneBad });
    });

    it("alone are not a checksum list", () => {
      expect(invoke(run, ["-c", "-w"], "# one\n#two\n")).toEqual({ code: 1, out: "", err: nothing });
    });

    it("are skipped by the real program", () => {
      expect(cli(tool, ["-c", "--strict", "-w"], tmp, `# c\n${sum}  plain\n`)).toEqual({
        code: 0,
        out: "plain: OK\n",
        err: "",
      });
    });
  });

  describe("-w", () => {
    const junk = "junk\x1b[2J\x07\u2028";
    const shown = "junk\\x1b[2J\\x07\\u{2028}";

    it("escapes the line it quotes", () => {
      const got = invoke(run, ["-c", "-w"], `${junk}\n${sum}  ${at("plain")}\n`);
      expect(got).toMatchObject({ code: 0, err: bad(shown) + oneBad });
    });

    it("escapes it in the real program", () => {
      expect(cli(tool, ["-c", "-w"], tmp, `${junk}\n${sum}  plain\n`)).toMatchObject({
        code: 0,
        err: bad(shown) + oneBad,
      });
    });
  });

  describe("-c escapes the names it prints", () => {
    // [the line's name field, escaped line?, how -c shows it]
    it.each<[string, boolean, string]>([
      ["plain", false, "plain"],
      ["a\\nb", true, "\\a\\nb"],
      ["c\\\\d", true, "\\c\\\\d"],
      // A line with no leading `\` is literal; the name still gets escaped.
      ["c\\d", false, "\\c\\\\d"],
      ["e\\rf", true, "\\e\\rf"],
      ["g\x1bh", false, "\\g\\x1bh"],
    ])("for %j", (field, escaped, shown) => {
      const line = (digest: string) => `${escaped ? "\\" : ""}${digest}  ${tmp}/${field}\n`;
      const prefixed = shown.startsWith("\\");
      const named = prefixed ? `\\${tmp}/${shown.slice(1)}` : `${tmp}/${shown}`;
      expect(invoke(run, ["-c"], line(sum))).toEqual({ code: 0, out: `${named}: OK\n`, err: "" });
      expect(invoke(run, ["-c"], line(zero))).toMatchObject({ code: 1, out: `${named}: FAILED\n` });
    });

    it("tells a real ESC from the four characters that spell it", () => {
      const got = invoke(run, ["-c"], `${zero}  ${at("g\x1bh")}\n\\${zero}  ${at("g\\\\x1bh")}\n`);
      expect(got.out).toBe(
        `\\${at("g\\x1bh")}: FAILED\n\\${at("g\\\\x1bh")}: FAILED open or read\n`,
      );
      expect(got.err).toContain(`${tool}: '${at("g\\x1bh")}': No such file or directory\n`);
    });

    it("escapes a name that cannot be read", () => {
      const got = invoke(run, ["-c"], `\\${sum}  no\\nsuch\x1b\n`);
      expect(got).toEqual({
        code: 1,
        out: "\\no\\nsuch\\x1b: FAILED open or read\n",
        err:
          `${tool}: 'no'$'\\n''such'$'\\033': No such file or directory\n` +
          `${tool}: WARNING: 1 listed file could not be read\n`,
      });
    });

    it.each(["a\\qb", "a\\", "a\\\\\\"])("counts the bad escape in %j as a bad line", (field) => {
      const got = invoke(run, ["-c", "-w"], `\\${sum}  ${field}\n${sum}  ${at("plain")}\n`);
      expect(got).toMatchObject({ code: 0, out: `${at("plain")}: OK\n`, err: bad(`\\${sum}  ${field}`) + oneBad });
    });

    it("reads a list with CRLF line endings, as GNU does", () => {
      expect(invoke(run, ["-c", "--strict"], `# c\r\n${sum}  ${at("plain")}\r\n\r\n`)).toEqual({
        code: 0,
        out: `${at("plain")}: OK\n`,
        err: "",
      });
    });

    it("escapes them in the real program", () => {
      const list = `\\${sum}  a\\nb\n${sum}  g\x1bh\n`;
      expect(cli(tool, ["-c"], tmp, list)).toEqual({ code: 0, out: "\\a\\nb: OK\n\\g\\x1bh: OK\n", err: "" });
    });

    it("escapes an operand it cannot read", () => {
      for (const args of [["-c"], []]) {
        const got = invoke(run, [...args, at("gone\x1b[2J")]);
        expect(got.code).toBe(1);
        expect(got.err).toContain("gone'$'\\033''[2J': No such file");
        expect(got.err).not.toContain("\x1b");
      }
    });
  });

  describe("hashing", () => {
    it.each<[string, string, string]>([
      ["plain", "", "plain"],
      ["a\nb", "\\", "a\\nb"],
      ["c\\d", "\\", "c\\\\d"],
      ["e\rf", "\\", "e\\rf"],
      // Not escaped by GNU either: the line is data, to be read back.
      ["g\x1bh", "", "g\x1bh"],
    ])("writes %j as GNU does", (name, prefix, written) => {
      const got = invoke(run, [at(name)]);
      expect(got).toEqual({ code: 0, out: `${prefix}${sum}  ${tmp}/${written}\n`, err: "" });
      expect(invoke(run, ["-b", at(name)]).out).toBe(`${prefix}${sum} *${tmp}/${written}\n`);
    });

    // NUL ends the record, so there is nothing to protect.
    it("escapes nothing under -z", () => {
      expect(invoke(run, ["-z", at("a\nb"), at("c\\d")]).out).toBe(`${sum}  ${at("a\nb")}\0${sum}  ${at("c\\d")}\0`);
    });

    const NAMES = ["plain", "a\nb", "c\\d", "e\rf", "g\x1bh", "i\u2028j"];

    it("writes a list that -c reads back", () => {
      const list = invoke(run, NAMES.map(at)).out;
      const got = invoke(run, ["-c", "--strict", "-w"], list);
      expect(got).toMatchObject({ code: 0, err: "" });
      expect(got.out.match(/: OK\n/g)).toHaveLength(NAMES.length);
    });

    it("round-trips a newline in a name through the real program", () => {
      const hashed = cli(tool, ["a\nb"], tmp);
      expect(hashed).toEqual({ code: 0, out: `\\${sum}  a\\nb\n`, err: "" });
      fs.writeFileSync(path.join(tmp, `${tool}.list`), hashed.out);
      expect(cli(tool, ["-c", "--strict", `${tool}.list`], tmp)).toEqual({ code: 0, out: "\\a\\nb: OK\n", err: "" });
    });
  });
});
