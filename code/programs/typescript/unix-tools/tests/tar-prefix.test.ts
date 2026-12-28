/**
 * tar-prefix.test.ts -- long names are read whole or not at all (#24043).
 *
 * A ustar header holds a path in two fields, `prefix` and `name`, joined by a
 * "/". GNU and pax archives use an extra header before the entry instead.
 * Reading only `name` gives a shorter path, which may be some other member's.
 *
 * The archives here were made by GNU tar (see `fixtures/tar-long-names.ts`).
 * Two of their members end in the same 100 bytes.
 */

import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { createArchive, createHeaderBlock, extractArchive, listArchive, run } from "../src/tar.js";
import type { ToolHost } from "../src/tool-io.js";
import { checksummed } from "./fixtures/tar-checksum.js";
import { archive } from "./fixtures/tar-long-names.js";

const [A, B, F] = ["a".repeat(60), "b".repeat(60), "f".repeat(50)];
const ONE = `one${A}/${B}/${F}`;
const TWO = `two${A}/${B}/${F}`;

let dir = "";
beforeEach(() => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), "tar-prefix-"));
  fs.mkdirSync(`${dir}/out`);
});
afterEach(() => {
  fs.rmSync(dir, { recursive: true, force: true });
});

/** Every file under `out`, by its path from there, with its contents. */
function extracted(at = `${dir}/out`, under = ""): Record<string, string> {
  return Object.assign(
    {},
    ...fs.readdirSync(at, { withFileTypes: true }).map((entry) =>
      entry.isDirectory()
        ? extracted(`${at}/${entry.name}`, `${under}${entry.name}/`)
        : { [under + entry.name]: fs.readFileSync(`${at}/${entry.name}`, "utf-8") },
    ),
  );
}

// ---------------------------------------------------------------------------
// The real program. One start each.
// ---------------------------------------------------------------------------

const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;
const TAR = fileURLToPath(new URL("../src/tar.ts", import.meta.url));

const tar = (...args: string[]) =>
  spawnSync(process.execPath, ["--import", TSX, TAR, ...args], {
    cwd: dir,
    encoding: "utf-8",
    timeout: 30_000,
  });

/** Write a fixture into the scratch directory. */
const put = (name: Parameters<typeof archive>[0]) =>
  fs.writeFileSync(`${dir}/in.tar`, archive(name));

describe("the real CLI and long names", () => {
  it("extracts two ustar members to their two full paths", () => {
    put("long-ustar");
    const result = tar("-xf", "in.tar", "-C", "out");
    expect([result.status, result.stderr]).toEqual([0, ""]);
    expect(extracted()).toEqual({ first: "FIRST\n", [ONE]: "ONE\n", [TWO]: "TWO\n" });
  }, 40_000);

  it("lists them whole", () => {
    put("long-ustar");
    const result = tar("-tf", "in.tar");
    expect([result.status, result.stdout]).toEqual([0, `first\n${ONE}\n${TWO}\n`]);
  }, 40_000);

  it.each<["long-gnu" | "long-posix" | "incremental-gnu", RegExp]>([
    ["long-gnu", /unsupported type "L"/],
    ["long-posix", /unsupported type "x"/],
    ["incremental-gnu", /unsupported type "D"|not ustar/],
  ])("-x writes nothing from %s", (name, message) => {
    put(name);
    const result = tar("-xf", "in.tar", "-C", "out");
    expect(result.status).toBe(2);
    expect(result.stderr).toMatch(message);
    expect(extracted()).toEqual({});
  }, 40_000);

  it.each<["long-gnu" | "long-posix", string]>([
    ["long-gnu", "L"],
    ["long-posix", "x"],
  ])("-t of %s reports, and prints no shortened name", (name, type) => {
    put(name);
    const result = tar("-tf", "in.tar");
    expect(result.status).toBe(2);
    // pax gives every entry an extension header, "first" included.
    expect(result.stdout).toBe(type === "x" ? "" : "first\n");
    expect(result.stderr).toContain(
      type === "x" ? "pax headers are not supported" : 'unsupported extension header "L"',
    );
    expect(result.stderr).not.toContain("bbbbbbbbbb");
  }, 40_000);

  it("-c refuses a name that does not fit, and writes no archive", () => {
    fs.mkdirSync(`${dir}/${"n".repeat(101)}`);
    const result = tar("-cf", "a.tar", "n".repeat(101));
    expect(result.status).toBe(2);
    expect(result.stderr).toContain("longer than 100 bytes");
    expect(fs.existsSync(`${dir}/a.tar`)).toBe(false);
  }, 40_000);
});

// ---------------------------------------------------------------------------
// The same, in process.
// ---------------------------------------------------------------------------

const OPTIONS = {
  preservePermissions: false, keepOldFiles: false, stripComponents: 0, verbose: false, filterFiles: [],
};

/** A one-file ustar archive with these exact bytes in its two name fields. */
function made(prefix: string | Buffer, name: string, magic = "ustar\x0000"): Buffer {
  const header = createHeaderBlock({
    name, mode: 0o644, uid: 0, gid: 0, size: 2, mtime: 0, typeflag: "0", linkname: "",
  });
  header.write(magic, 257, "latin1");
  Buffer.from(prefix).copy(header, 345);
  checksummed(header);
  const data = Buffer.alloc(512);
  data.write("x\n");
  return Buffer.concat([header, data, Buffer.alloc(1024)]);
}

describe("the joined name is what is checked", () => {
  const refused = (data: Buffer, message: RegExp) => {
    expect(() => extractArchive(data, `${dir}/out`, OPTIONS)).toThrow(message);
    expect(extracted()).toEqual({});
    expect(fs.readdirSync(dir)).toEqual(["out"]);
  };

  it.each<[string, string | Buffer, string, RegExp]>([
    ["a '..' in the prefix", "a/..", "x", /'\.\.' segment/],
    ["a prefix that climbs out", "..", "x", /'\.\.' segment/],
    ["an absolute prefix", "/tmp", "x", /absolute/],
    ["a backslash in the prefix", "a\\b", "x", /backslash/],
    ["a drive letter in the prefix", "C:", "x", /drive letter/],
    ["a prefix that is not UTF-8", Buffer.from("caf\xe9", "latin1"), "x", /not UTF-8/],
    ["U+FFFD in the prefix", "caf\uFFFD", "x", /not UTF-8/],
    ["a character split between the fields", Buffer.from([0xc3]), "x", /not UTF-8/],
    ["a prefix and no name", "a", "", /prefix and no name/],
  ])("%s", (_case, prefix, name, message) => {
    refused(made(prefix, name), message);
  });

  it.each([
    ["GNU's magic", "ustar  \x00"],
    ["no magic", "\0\0\0\0\0\0\0\0"],
  ])("a prefix under %s", (_case, magic) => {
    const data = made("p", "x", magic);
    refused(data, /not ustar/);
    expect(listArchive(data)[0].problem).toMatch(/not ustar/);
  });

  it("refuses GNU's own incremental header, whose times sit in that field", () => {
    const entries = listArchive(archive("incremental-gnu"));
    expect(entries.filter((e) => e.typeflag === "0")[0].problem).toMatch(/not ustar/);
  });

  // A long joined name can take the path past what the system will look up.
  it.skipIf(process.platform !== "linux")("writes nothing where it cannot look first", () => {
    let deep = `${dir}/out`;
    while (deep.length + 201 < 4000) deep += `/${"d".repeat(200)}`;
    deep += `/${"d".repeat(4000 - deep.length - 1)}`;
    fs.mkdirSync(deep, { recursive: true });
    const data = made("p".repeat(150), "x");
    expect(() => extractArchive(data, deep, OPTIONS)).toThrow(/ENAMETOOLONG/);
    expect(fs.readdirSync(deep)).toEqual([]);
  });

  it("fills all of both fields", () => {
    const prefix = `${"p".repeat(100)}/${"q".repeat(54)}`;
    const name = "n".repeat(100);
    expect(listArchive(made(prefix, name))[0].name).toBe(`${prefix}/${name}`);
  });

  it("selects a member by its whole name, never by its last part", () => {
    const only = (file: string) =>
      extractArchive(archive("long-ustar"), `${dir}/out`, { ...OPTIONS, filterFiles: [file] });
    expect(only(F)).toEqual([]);
    expect(only(TWO)).toEqual([TWO]);
    expect(extracted()).toEqual({ [TWO]: "TWO\n" });
  });

  it("hides a pax entry's name even when its header holds only times", () => {
    const entries = listArchive(archive("short-posix"));
    expect(entries.map((e) => e.problem !== undefined)).toEqual([true]);
  });

  it("createArchive refuses a long name rather than cut it", () => {
    fs.writeFileSync(`${dir}/${"n".repeat(101)}`, "");
    expect(() => createArchive(["n".repeat(101)], dir)).toThrow(/longer than 100 bytes/);
  });
});

describe("extension headers that replace what follows", () => {
  /** An entry of this type, holding `body`. */
  const entry = (typeflag: string, name: string, body = "") => {
    const header = createHeaderBlock({
      name, mode: 0o644, uid: 0, gid: 0, size: body.length, mtime: 0, typeflag, linkname: "",
    });
    const data = Buffer.alloc(Math.ceil(body.length / 512) * 512);
    data.write(body);
    return Buffer.concat([header, data]);
  };
  const listed = (...blocks: Buffer[]) =>
    listArchive(Buffer.concat([...blocks, Buffer.alloc(1024)]))
      .filter((e) => e.problem === undefined)
      .map((e) => e.name);
  const after = [entry("0", "next"), entry("0", "later")];

  // No record is read, so what a header says it replaces does not matter.
  // GNU takes blanks before a keyword that a stricter pattern would miss.
  it.each<[string, string, string, string[]]>([
    ["x with a path", "x", "11 path=zz\n", []],
    ["x with two blanks before its keyword", "x", "12  path=zz\n", []],
    ["x with a length that is wrong", "x", "99 path=zz\n", []],
    ["x with no length at all", "x", "path=zz\n", []],
    ["x that names no path", "x", "14 comment=hi\n", []],
    ["Solaris X", "X", "11 path=zz\n", []],
    ["GNU L", "L", "zz\0", ["later"]],
    ["GNU K", "K", "zz\0", ["later"]],
    ["g with a comment, as git archive writes", "g", "14 comment=hi\n", []],
    ["g with a path", "g", "11 path=zz\n", []],
  ])("%s", (_case, type, body, names) => {
    expect(listed(entry(type, "ext", body), ...after)).toEqual(names);
  });

  // pax says "real" holds two blocks; its own header says none. A reader that
  // believes the header takes those blocks for more headers, and lists
  // "phantom", which is no member (GNU tar lists "real" and "after").
  it.each(["x", "X"])("lists no phantom member after a %s that changes a size", (type) => {
    const data = Buffer.concat([
      entry(type, "ext", "13 size=1024\n"),
      entry("0", "real"),
      entry("0", "phantom"),
      Buffer.alloc(512),
      entry("0", "after"),
      Buffer.alloc(1024),
    ]);
    const entries = listArchive(data);
    expect(entries.map((e) => e.name)).not.toContain("phantom");
    expect(entries.filter((e) => e.problem === undefined)).toEqual([]);
    expect(entries.map((e) => e.problem)).toEqual([
      `pax headers are not supported ("${type}"); the rest of the listing is not shown`,
    ]);
  });

  it("GNU K and L together still withhold the entry they describe", () => {
    expect(listed(entry("K", "k", "t\0"), entry("L", "l", "n\0"), ...after)).toEqual(["later"]);
  });
});

describe("tar -t, given a fake host", () => {
  /** List a fixture in process and report what was said. */
  function list(name: Parameters<typeof archive>[0]) {
    const seen = { out: "", err: "" };
    const host = {
      argv: ["node", "tar", "-tf", `${dir}/in.tar`],
      env: {},
      stdout: { write: (text: string) => ((seen.out += text), true) },
      stderr: { write: (text: string) => void (seen.err += text) },
      exitCode: 0,
    };
    put(name);
    run(host as unknown as ToolHost);
    return { ...seen, status: host.exitCode };
  }

  it("says which headers it could not read, and fails", () => {
    const result = list("long-gnu");
    expect([result.status, result.out]).toEqual([2, "first\n"]);
    expect(result.err.match(/^tar: unsupported extension header "L"/gm)).toHaveLength(2);
    expect(result.err.match(/^tar: not listing an entry/gm)).toHaveLength(2);
  });

  it("succeeds quietly on ustar long names", () => {
    expect(list("long-ustar")).toEqual({ status: 0, err: "", out: `first\n${ONE}\n${TWO}\n` });
  });
});
