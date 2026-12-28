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
import { parseCommandLine } from "../src/tool-io.js";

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
    ["xargs", "-d", BAD, "rm"],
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
