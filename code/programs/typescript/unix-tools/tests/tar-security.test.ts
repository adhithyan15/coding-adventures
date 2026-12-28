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
import { spawnReal } from "./real-cli.js";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import {
  createArchive,
  createHeaderBlock,
  extractArchive,
  listArchive,
} from "../src/tar.js";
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
    ["empty name", ""],
    ["the output directory itself, as a file", "."],
  ];

  // Read as 7-bit ASCII, byte 0x80 became NUL and 0xAE became ".". Headers
  // are now read as UTF-8, where neither byte is valid on its own (#24028).
  it.each([
    ["a byte that ASCII read as NUL", "a\x80b"],
    ["bytes that ASCII read as a parent segment", "\xae\xae/escape"],
  ])("refuses %s", (_label, name) => {
    const data = archive({ name: "ok.txt", body: "ok" }, { name, body: "bad" });
    expect(() => extract(data)).toThrow(/not UTF-8/);
    expect(fs.readdirSync(out)).toEqual([]);
  });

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
    const fifo = path.join(out, "f");
    expect(spawnReal("mkfifo", [fifo], { cwd: out, timeout: 10_000 }).status).toBe(0);
    // Opening a FIFO for writing blocks until there is a reader, and a blocked
    // synchronous call cannot be timed out. Being that reader ourselves means
    // an extractor that does open it returns, and the assertion below fails.
    const reader = fs.openSync(fifo, fs.constants.O_RDONLY | fs.constants.O_NONBLOCK);
    try {
      extract(archive({ name: "f", body: "new" }));
      expect(fs.lstatSync(fifo).isFile()).toBe(true);
    } finally {
      fs.closeSync(reader);
    }
  });

  it("still keeps an existing file with keep-old-files", () => {
    fs.writeFileSync(path.join(out, "f"), "old");
    extract(archive({ name: "f", body: "new" }), { keepOldFiles: true });
    expect(fs.readFileSync(path.join(out, "f"), "utf-8")).toBe("old");
  });
});

describe.skipIf(!posix)("CWE-732: preserved permissions are limited", () => {
  const bits = (p: string) => fs.statSync(p).mode & 0o7777;

  it("creates a private file as private, even without -p", () => {
    extract(archive({ name: "key", body: "k", mode: 0o600 }));
    expect(bits(path.join(out, "key"))).toBe(0o600);
  });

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

describe("CWE-20: only regular files and directories are extracted", () => {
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

describe("CWE-460: a filesystem conflict is not all-or-nothing", () => {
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

describe("CWE-20: the tar command acts on exactly what it was given", () => {
  const packageDir = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

  /** Run the real program; a failure throws what it said. */
  function tar(...args: string[]): string {
    const got = spawnReal(
      process.execPath,
      [path.join(packageDir, "node_modules/tsx/dist/cli.mjs"), path.join(packageDir, "src/tar.ts"), ...args],
      { cwd: sandbox, encoding: "utf-8", timeout: 20_000 },
    );
    if (got.status !== 0) throw new Error(got.stderr);
    return got.stdout;
  }

  it("archives the operand, and extracts only what the filter names", () => {
    fs.writeFileSync(path.join(outside, "ok"), "ok");
    fs.writeFileSync(path.join(outside, "other"), "other");
    const file = path.join(sandbox, "a.tar");

    tar("-cf", file, "-C", outside, "ok", "other");
    expect(tar("-tf", file).trim().split("\n")).toEqual(["ok", "other"]);

    tar("-xf", file, "-C", out, "ok");
    expect(fs.readdirSync(out)).toEqual(["ok"]);
  }, 60_000);

  const unimplemented = [
    ["--exclude=ok"],
    ["-z"],
    ["-j"],
    ["-J"],
    ["-h"],
    ["--dereference"],
    ["--wildcards"],
  ];

  for (const [flag] of unimplemented) {
    it(`refuses ${flag} instead of ignoring it`, () => {
      fs.writeFileSync(path.join(outside, "ok"), "ok");
      const file = path.join(sandbox, "a.tar");
      expect(() => tar(flag, "-cf", file, "-C", outside, "ok")).toThrow(/is not supported/);
      expect(fs.existsSync(file)).toBe(false);
    }, 30_000);
  }

  for (const flag of ["-r", "-u"]) {
    it(`refuses the unimplemented operation ${flag}`, () => {
      expect(() => tar(flag, "-f", path.join(sandbox, "a.tar"), "x")).toThrow(/is not supported/);
    }, 30_000);
  }
});

describe.skipIf(!posix)("CWE-59: create stores symbolic links and never follows them", () => {
  // `outside` plays the part of everything the user did not ask to archive.
  let tree: string;

  beforeEach(() => {
    tree = path.join(sandbox, "tree");
    fs.mkdirSync(tree);
    fs.writeFileSync(path.join(outside, "secret"), "TOPSECRET");
  });

  const summary = (data: Buffer) =>
    listArchive(data).map((e) => [e.name, e.typeflag, e.linkname, e.size]);

  it("keeps a linked file's contents out of the archive", () => {
    fs.symlinkSync("../outside/secret", path.join(tree, "innocent"));
    const { buffer } = createArchive(["tree"], sandbox);
    expect(buffer.includes("TOPSECRET")).toBe(false);
    expect(summary(buffer)).toEqual([
      ["tree/", "5", "", 0],
      ["tree/innocent", "2", "../outside/secret", 0],
    ]);
  });

  it("does not descend into a linked directory", () => {
    fs.symlinkSync(outside, path.join(tree, "dir"));
    const { buffer } = createArchive(["tree"], sandbox);
    expect(buffer.includes("TOPSECRET")).toBe(false);
    expect(listArchive(buffer).map((e) => e.name)).toEqual(["tree/", "tree/dir"]);
  });

  it("terminates on a directory cycle", () => {
    fs.symlinkSync(".", path.join(tree, "loop"));
    const { buffer } = createArchive(["tree"], sandbox);
    expect(listArchive(buffer).map((e) => e.name)).toEqual(["tree/", "tree/loop"]);
  });

  it("stores a symlink operand as a link", () => {
    fs.symlinkSync("outside", path.join(sandbox, "operand"));
    const { buffer } = createArchive(["operand"], sandbox);
    expect(buffer.includes("TOPSECRET")).toBe(false);
    expect(summary(buffer)).toEqual([["operand", "2", "outside", 0]]);
  });

  it("stores a dangling link", () => {
    fs.symlinkSync("nowhere", path.join(tree, "d"));
    expect(summary(createArchive(["tree/d"], sandbox).buffer))
      .toEqual([["tree/d", "2", "nowhere", 0]]);
  });

  it("refuses a link target that does not fit, or is not ASCII", () => {
    fs.symlinkSync("t".repeat(101), path.join(tree, "long"));
    fs.symlinkSync("caf\u00e9", path.join(tree, "accent"));
    expect(() => createArchive(["tree/long"], sandbox)).toThrow(/100 bytes/);
    expect(() => createArchive(["tree/accent"], sandbox)).toThrow(/non-ASCII/);
  });

  it("produces archives that this extractor declines", () => {
    fs.symlinkSync("x", path.join(tree, "l"));
    expect(() => extract(createArchive(["tree"], sandbox).buffer)).toThrow(/link entry/);
  });
});

describe("CWE-20: create never truncates or rewrites a name", () => {
  it("accepts exactly 100 bytes", () => {
    const name = "n".repeat(100);
    fs.writeFileSync(path.join(outside, name), "");
    expect(listArchive(createArchive([name], outside).buffer)[0].name).toBe(name);
  });

  it("refuses a file name over 100 bytes", () => {
    const name = "n".repeat(101);
    fs.writeFileSync(path.join(outside, name), "");
    expect(() => createArchive([name], outside)).toThrow(/100 bytes/);
  });

  it("refuses a directory whose trailing slash does not fit", () => {
    const name = "n".repeat(100);
    fs.mkdirSync(path.join(outside, name));
    expect(() => createArchive([name], outside)).toThrow(/100 bytes/);
  });

  it("refuses a non-ASCII name", () => {
    fs.writeFileSync(path.join(outside, "caf\u00e9"), "");
    expect(() => createArchive(["."], outside)).toThrow(/non-ASCII/);
  });
});
