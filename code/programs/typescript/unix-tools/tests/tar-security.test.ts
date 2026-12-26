/**
 * Security tests for tar extraction.
 *
 * An archive is untrusted input: every name in it was chosen by whoever built
 * it. Extraction must only ever create things *inside* the output directory.
 * Two weaknesses are covered here:
 *
 *   CWE-22  path traversal  -- the *name* points outside ("../escape")
 *   CWE-59  link following  -- the name looks fine, but a symbolic link on the
 *                              way there leads outside
 *
 * Each test builds a sandbox:
 *
 *     sandbox/
 *       out/       <- extraction target
 *       outside/   <- must never be touched
 *
 * and asserts both that extraction refuses the archive and that nothing new
 * appeared anywhere except where it was allowed to.
 */

import { describe, it, expect, beforeEach, afterEach } from "vitest";
import * as fs from "node:fs";
import { execFileSync } from "node:child_process";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { createHeaderBlock, extractArchive } from "../src/tar.js";
import { assertNoSymlink, resolveInside, type PathInspector } from "../src/tar-safety.js";

interface Entry {
  name: string;
  body?: string;
  typeflag?: string;
  linkname?: string;
  mode?: number;
}

/** Build an archive with arbitrary (including hostile) headers. */
function archive(...entries: Entry[]): Buffer {
  const blocks: Buffer[] = [];
  for (const e of entries) {
    const body = Buffer.from(e.body ?? "");
    blocks.push(createHeaderBlock({
      name: e.name,
      mode: e.mode ?? 0o644,
      uid: 0,
      gid: 0,
      size: body.length,
      mtime: 0,
      typeflag: e.typeflag ?? "0",
      linkname: e.linkname ?? "",
    }));
    if (body.length > 0) {
      const padded = Buffer.alloc(Math.ceil(body.length / 512) * 512);
      body.copy(padded);
      blocks.push(padded);
    }
  }
  blocks.push(Buffer.alloc(1024));
  return Buffer.concat(blocks);
}

let sandbox: string;
let out: string;
let outside: string;

beforeEach(() => {
  sandbox = fs.mkdtempSync(path.join(os.tmpdir(), "tar-sec-"));
  out = path.join(sandbox, "out");
  outside = path.join(sandbox, "outside");
  fs.mkdirSync(out);
  fs.mkdirSync(outside);
});

afterEach(() => {
  fs.rmSync(sandbox, { recursive: true, force: true });
});

function extract(
  data: Buffer,
  extra: {
    preservePermissions?: boolean;
    stripComponents?: number;
    keepOldFiles?: boolean;
    filterFiles?: string[];
  } = {},
): string[] {
  return extractArchive(data, out, {
    preservePermissions: false,
    keepOldFiles: false,
    stripComponents: 0,
    verbose: false,
    filterFiles: [],
    ...extra,
  });
}

/** Nothing escaped: the sandbox holds only `out` and an empty `outside`. */
function expectNoEscape(): void {
  expect(fs.readdirSync(sandbox).sort()).toEqual(["out", "outside"]);
  expect(fs.readdirSync(outside)).toEqual([]);
}

describe("CWE-22: hostile entry names are refused before anything is written", () => {
  const hostile: Array<[string, string]> = [
    ["parent segment", "../escape"],
    ["buried parent segments", "a/../../escape"],
    ["parent segment that stays inside", "a/../b"],
    ["absolute path", "/abs"],
    ["Windows parent segment", "..\\x"],
    ["Windows UNC path", "\\\\host\\share\\x"],
    ["drive letter", "C:/x"],
    ["drive-relative", "C:x"],
    ["drive letter after a dot segment", "./C:x"],
    ["parent segment with trailing dot and space", ".. ./x"],
    // Byte 0x80 decodes to NUL when a header is read as 7-bit ASCII.
    ["NUL from a high byte", "a\x80b"],
    // Byte 0xAE decodes to "." the same way.
    ["parent segment from high bytes", "\xae\xae/escape"],
    ["empty name", ""],
    ["the output directory itself, as a file", "."],
  ];

  for (const [label, name] of hostile) {
    it(`refuses ${label}`, () => {
      // The innocent entry comes first: it must not be written either.
      const data = archive({ name: "ok.txt", body: "ok" }, { name, body: "bad" });
      expect(() => extract(data)).toThrow(/refusing/);
      expect(fs.readdirSync(out)).toEqual([]);
      expectNoEscape();
    });
  }

  it("refuses a hostile name that strip-components would otherwise launder", () => {
    const data = archive({ name: "/abs/file", body: "bad" });
    expect(() => extract(data, { stripComponents: 1 })).toThrow(/refusing/);
    expectNoEscape();
  });

  it("refuses a name that becomes a drive letter after stripping", () => {
    const data = archive({ name: "a/C:x", body: "bad" });
    expect(() => extract(data, { stripComponents: 1 })).toThrow(/refusing/);
    expectNoEscape();
  });

  it("still accepts ordinary names, including ./ prefixes and dotted files", () => {
    const data = archive(
      { name: "./", typeflag: "5" },
      { name: "./d/", typeflag: "5" },
      { name: "./d/..hidden", body: "h" },
      { name: "d//e..txt", body: "e" },
    );
    extract(data);
    expect(fs.readdirSync(path.join(out, "d")).sort()).toEqual(["..hidden", "e..txt"]);
  });

  it("ignores entries the file filter leaves out", () => {
    const data = archive({ name: "../escape", body: "bad" }, { name: "ok.txt", body: "ok" });
    expect(extract(data, { filterFiles: ["ok.txt"] })).toEqual(["ok.txt"]);
    expectNoEscape();
  });
});

describe("CWE-59: link entries in the archive are refused", () => {
  it("refuses a symlink entry followed by a file through it", () => {
    const data = archive(
      { name: "link", typeflag: "2", linkname: ".." },
      { name: "link/x", body: "bad" },
    );
    expect(() => extract(data)).toThrow(/refusing .*link/);
    expect(fs.readdirSync(out)).toEqual([]);
    expectNoEscape();
  });

  it("refuses a hard link to an outside target", () => {
    fs.writeFileSync(path.join(sandbox, "secret"), "s");
    const data = archive({ name: "hard", typeflag: "1", linkname: "../secret" });
    expect(() => extract(data)).toThrow(/refusing .*link/);
    expect(fs.readdirSync(out)).toEqual([]);
  });

  it("refuses a symlink entry whose target stays inside", () => {
    const data = archive({ name: "s", typeflag: "2", linkname: "t" });
    expect(() => extract(data)).toThrow(/refusing .*link/);
    expect(fs.readdirSync(out)).toEqual([]);
  });
});

describe("CWE-59: symbolic links already in the output directory are not followed", () => {
  it("refuses to write through a directory link", () => {
    fs.symlinkSync(outside, path.join(out, "link"), "junction");
    const data = archive({ name: "ok.txt", body: "ok" }, { name: "link/x", body: "bad" });
    expect(() => extract(data)).toThrow(/refusing .*symbolic link/);
    expect(fs.readdirSync(out)).toEqual(["link"]);
    expectNoEscape();
  });

  it("refuses to create a directory through a directory link", () => {
    fs.symlinkSync(outside, path.join(out, "link"), "junction");
    const data = archive({ name: "link/sub/", typeflag: "5" });
    expect(() => extract(data)).toThrow(/refusing .*symbolic link/);
    expectNoEscape();
  });

  it("refuses to overwrite the target of a file link", () => {
    const victim = path.join(outside, "victim");
    fs.writeFileSync(victim, "original");
    fs.symlinkSync(victim, path.join(out, "f"));
    expect(() => extract(archive({ name: "f", body: "bad" }))).toThrow(/refusing .*symbolic link/);
    expect(fs.readFileSync(victim, "utf-8")).toBe("original");
  });

  it("refuses a dangling file link, even with keep-old-files", () => {
    fs.symlinkSync(path.join(outside, "new"), path.join(out, "f"));
    expect(() => extract(archive({ name: "f", body: "bad" }), { keepOldFiles: true }))
      .toThrow(/refusing .*symbolic link/);
    expectNoEscape();
  });

  it("allows the output directory itself to be a link", () => {
    const alias = path.join(sandbox, "alias");
    fs.symlinkSync(out, alias, "junction");
    extractArchive(archive({ name: "a", body: "a" }), alias, {
      preservePermissions: false,
      keepOldFiles: false,
      stripComponents: 0,
      verbose: false,
      filterFiles: [],
    });
    expect(fs.readFileSync(path.join(out, "a"), "utf-8")).toBe("a");
  });
});

describe("tar-safety: the second layer of checks, with a fake filesystem", () => {
  const root = path.resolve("root");

  /** An inspector that knows only what the test tells it. */
  function fake(entries: Record<string, "symlink" | "other">): PathInspector {
    return { kindOf: (p) => entries[p] ?? "missing" };
  }

  it("CWE-22: refuses a path outside the root even if the name check were bypassed", () => {
    expect(() => resolveInside(root, "../x", false)).toThrow(/outside/);
    expect(() => resolveInside(root, "../root-sibling/x", false)).toThrow(/outside/);
  });

  it("CWE-59: refuses a link at any depth", () => {
    const inspector = fake({
      [path.join(root, "a")]: "other",
      [path.join(root, "a", "b")]: "symlink",
    });
    const target = path.join(root, "a", "b", "c");
    expect(() => assertNoSymlink(root, target, inspector, "a/b/c")).toThrow(/symbolic link/);
  });

  it("stops at the first missing component", () => {
    const seen: string[] = [];
    assertNoSymlink(root, path.join(root, "a", "b"), {
      kindOf: (p) => { seen.push(p); return "missing"; },
    }, "a/b");
    expect(seen).toEqual([path.join(root, "a")]);
  });
});

// Hard links, FIFOs and permission bits are POSIX notions.
const posix = process.platform !== "win32";

describe.skipIf(!posix)("CWE-59: what is already on disk is replaced, not written into", () => {
  it("leaves the other name of a planted hard link unchanged", () => {
    const victim = path.join(outside, "victim");
    fs.writeFileSync(victim, "original");
    fs.linkSync(victim, path.join(out, "f"));
    extract(archive({ name: "f", body: "new" }));
    expect(fs.readFileSync(victim, "utf-8")).toBe("original");
    expect(fs.readFileSync(path.join(out, "f"), "utf-8")).toBe("new");
  });

  it("replaces a planted FIFO instead of blocking on it", () => {
    execFileSync("mkfifo", [path.join(out, "f")]);
    extract(archive({ name: "f", body: "new" }));
    expect(fs.lstatSync(path.join(out, "f")).isFile()).toBe(true);
  });

  it("still keeps an existing file with keep-old-files", () => {
    fs.writeFileSync(path.join(out, "f"), "old");
    extract(archive({ name: "f", body: "new" }), { keepOldFiles: true });
    expect(fs.readFileSync(path.join(out, "f"), "utf-8")).toBe("old");
  });
});

describe.skipIf(!posix)("CWE-732: preserved permissions are limited", () => {
  const bits = (p: string) => fs.statSync(p).mode & 0o7777;

  it("applies no setuid, setgid or sticky bit", () => {
    extract(
      archive(
        { name: "d/", typeflag: "5", mode: 0o7755 },
        { name: "f", body: "x", mode: 0o6755 },
      ),
      { preservePermissions: true },
    );
    expect(bits(path.join(out, "d"))).toBe(0o755);
    expect(bits(path.join(out, "f"))).toBe(0o755);
  });

  it("never changes the mode of the output directory itself", () => {
    fs.chmodSync(out, 0o700);
    extract(archive({ name: "./", typeflag: "5", mode: 0o777 }), { preservePermissions: true });
    expect(bits(out)).toBe(0o700);
  });
});

describe("only regular files and directories are extracted", () => {
  const refused: Array<[string, string]> = [
    ["a character device", "3"],
    ["a block device", "4"],
    ["a FIFO", "6"],
    ["a GNU long name", "L"],
    ["a GNU long link name", "K"],
    ["a PAX header", "x"],
    ["a PAX global header", "g"],
    ["a GNU sparse file", "S"],
    ["an unknown type", "Z"],
  ];

  for (const [label, typeflag] of refused) {
    it(`refuses ${label}`, () => {
      const data = archive({ name: "ok.txt", body: "ok" }, { name: "n", typeflag });
      expect(() => extract(data)).toThrow(/refusing .*unsupported type/);
      expect(fs.readdirSync(out)).toEqual([]);
    });
  }

  it("refuses one even when the file filter or strip-components would skip it", () => {
    // Such a header changes what a *later* entry means, so skipping it would
    // extract something other than what the archive describes.
    const data = archive({ name: "meta", typeflag: "x" }, { name: "d/ok", body: "ok" });
    expect(() => extract(data, { filterFiles: ["d/ok"] })).toThrow(/unsupported type/);
    expect(() => extract(data, { stripComponents: 1 })).toThrow(/unsupported type/);
    expect(fs.readdirSync(out)).toEqual([]);
  });

  it("accepts contiguous files (type 7)", () => {
    extract(archive({ name: "c", body: "c", typeflag: "7" }));
    expect(fs.readFileSync(path.join(out, "c"), "utf-8")).toBe("c");
  });
});

describe("a filesystem conflict is not all-or-nothing", () => {
  it("keeps the entries written before the one that fails", () => {
    const data = archive(
      { name: "first", body: "1" },
      { name: "a", body: "2" },
      { name: "a/b", body: "3" },
    );
    expect(() => extract(data)).toThrow(/EEXIST/);
    expect(fs.readdirSync(out).sort()).toEqual(["a", "first"]);
  });
});

describe("the tar command passes its file operands on", () => {
  const packageDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

  /** Run the real program. VITEST is blanked so that its `main()` runs. */
  function tar(...args: string[]): string {
    return execFileSync(
      process.execPath,
      [path.join(packageDir, "node_modules/tsx/dist/cli.mjs"), path.join(packageDir, "src/tar.ts"), ...args],
      { env: { ...process.env, VITEST: "" }, encoding: "utf-8" },
    );
  }

  it("archives the operand, and extracts only what the filter names", () => {
    fs.writeFileSync(path.join(outside, "ok"), "ok");
    fs.writeFileSync(path.join(outside, "other"), "other");
    const file = path.join(sandbox, "a.tar");

    tar("-cf", file, "-C", outside, "ok", "other");
    expect(tar("-tf", file).trim().split("\n")).toEqual(["ok", "other"]);

    tar("-xf", file, "-C", out, "ok");
    expect(fs.readdirSync(out)).toEqual(["ok"]);
  }, 30_000);
});
