// Tests for the file port, its scoping, and the library's reaction to every
// way a port can fail.
//
// `doc-shard.test.ts` exercises the library through the real port on real
// files. This file covers what real files cannot reach portably: a directory
// that is busy (EBUSY), unreadable (EACCES) or out of descriptors (EMFILE), a
// read that fails after a listing succeeded, and a library bug that asks for
// a path it was never granted. Each of those is a port that wraps the real
// one; nothing is patched.

import { mkdirSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  type DocShardPlan,
  assertRealDocFile,
  isDocSharded,
  listDocShardNames,
  readDocShards,
  readDocumentFile,
} from "../src/doc-shard.js";
import { type DocShardFiles, errorCode, scopeDocShardFiles } from "../src/files.js";
import { nodeDocShardFiles as files } from "../src/node-files.js";
import { codedError, faultingFiles, recordingFiles, tempRoot } from "./support.js";

const PLAN: DocShardPlan = { path: "x/DOC.md", headingLevel: 2, newestFirst: true };
const isWindows = process.platform === "win32";

const scratch = tempRoot("doc-shard-files-");
afterAll(scratch.cleanup);

/** A sharded document `<name>.md` with `_meta.md` and the given shards. */
function shardedDocument(name: string, shards: Record<string, string>): string {
  const document = join(scratch.root, `${name}.md`);
  const directory = join(scratch.root, `${name}.d`);
  mkdirSync(directory, { recursive: true });
  for (const [file, body] of Object.entries(shards)) writeFileSync(join(directory, file), body);
  return document;
}

describe("the node:fs port", () => {
  it("classifies a file, a directory and an absent path without following links", () => {
    const file = join(scratch.root, "plain.txt");
    writeFileSync(file, "x");
    expect(files.kind(file)).toBe("file");
    expect(files.kind(scratch.root)).toBe("directory");
    expect(files.kind(join(scratch.root, "nope"))).toBe("absent");
    // ENOTDIR: a parent component is a file, so the path cannot exist.
    expect(files.kind(join(file, "inner"))).toBe("absent");
  });

  it.skipIf(isWindows)("reports a link as a link, dangling or not, in kind and in list", () => {
    const directory = join(scratch.root, "links");
    mkdirSync(directory);
    symlinkSync(join(scratch.root, "missing-target"), join(directory, "dangling.md"));
    mkdirSync(join(directory, "sub"));
    writeFileSync(join(directory, "real.md"), "x");
    expect(files.kind(join(directory, "dangling.md"))).toBe("symlink");
    const listed = [...files.list(directory)].sort((a, b) => (a.name < b.name ? -1 : 1));
    expect(listed).toEqual([
      { name: "dangling.md", kind: "symlink" },
      { name: "real.md", kind: "file" },
      { name: "sub", kind: "directory" },
    ]);
  });

  it.skipIf(isWindows)("reports a device as other", () => {
    expect(files.kind("/dev/null")).toBe("other");
    expect(files.list("/dev").some((entry) => entry.kind === "other")).toBe(true);
  });

  it("re-throws every failure that does not mean absent", () => {
    // ENAMETOOLONG is a failure that is not absence and is portable to provoke.
    const tooLong = join(scratch.root, "n".repeat(5000));
    expect(() => files.kind(tooLong)).toThrow();
    let code: string | undefined;
    try {
      files.kind(tooLong);
    } catch (cause) {
      code = errorCode(cause);
    }
    expect(code === "ENOENT" || code === "ENOTDIR").toBe(false);
  });

  it("creates exclusively, replaces, reads, canonicalises and removes", () => {
    const directory = join(scratch.root, "made", "deep");
    files.makeDirectory(directory);
    const file = join(directory, "a.md");
    files.createText(file, "one");
    expect(() => files.createText(file, "two")).toThrow();
    expect(files.readText(file)).toBe("one");
    files.replaceText(file, "three");
    expect(files.readText(file)).toBe("three");
    expect(files.realpath(directory)).toBe(files.realpath(join(directory, ".")));
    files.removeFile(file);
    expect(files.kind(file)).toBe("absent");
  });

  it.skipIf(isWindows)("does not follow a link planted where an exclusive create writes", () => {
    const target = join(scratch.root, "victim.txt");
    writeFileSync(target, "untouched");
    const planted = join(scratch.root, "planted.md");
    symlinkSync(target, planted);
    expect(() => files.createText(planted, "overwritten")).toThrow();
    expect(files.readText(target)).toBe("untouched");
  });

  it("is frozen, so nobody can swap a method later", () => {
    expect(Object.isFrozen(files)).toBe(true);
  });
});

describe("errorCode", () => {
  it("reads a string code and nothing else", () => {
    expect(errorCode(codedError("EBUSY"))).toBe("EBUSY");
    expect(errorCode(new Error("no code"))).toBeUndefined();
    expect(errorCode({ code: 13 })).toBeUndefined();
    expect(errorCode("EBUSY")).toBeUndefined();
    expect(errorCode(null)).toBeUndefined();
  });
});

describe("scopeDocShardFiles", () => {
  const { files: recorder, calls } = recordingFiles(files);
  const inside = join(scratch.root, "scoped");
  mkdirSync(inside, { recursive: true });
  const scoped = scopeDocShardFiles(recorder, (_operation, path) => path.startsWith(inside), "a test scope");

  it("passes every operation inside the scope through to the inner port", () => {
    const file = join(inside, "a.md");
    scoped.makeDirectory(inside);
    scoped.createText(file, "one");
    scoped.replaceText(file, "two");
    expect(scoped.readText(file)).toBe("two");
    expect(scoped.kind(file)).toBe("file");
    expect(scoped.list(inside).map((entry) => entry.name)).toEqual(["a.md"]);
    expect(scoped.realpath(inside)).toBe(files.realpath(inside));
    scoped.removeFile(file);
    expect(calls.map((call) => call.operation)).toEqual([
      "makeDirectory", "createText", "replaceText", "readText", "kind", "list", "realpath", "removeFile",
    ]);
  });

  it("refuses every operation outside the scope BEFORE the inner port sees it", () => {
    const outside = join(scratch.root, "outside.md");
    const before = calls.length;
    const attempts: Array<() => unknown> = [
      () => scoped.kind(outside),
      () => scoped.readText(outside),
      () => scoped.list(scratch.root),
      () => scoped.realpath(outside),
      () => scoped.makeDirectory(outside),
      () => scoped.createText(outside, "x"),
      () => scoped.replaceText(outside, "x"),
      () => scoped.removeFile(outside),
    ];
    for (const attempt of attempts) expect(attempt).toThrow(/outside the granted scope \(a test scope\)/);
    expect(calls.length).toBe(before);
    expect(files.kind(outside)).toBe("absent");
  });

  it("decides per operation, so canonicalising can be allowed without reading", () => {
    const narrow = scopeDocShardFiles(files, (operation) => operation === "realpath", "realpath only");
    expect(narrow.realpath(scratch.root)).toBe(files.realpath(scratch.root));
    expect(() => narrow.kind(scratch.root)).toThrow(/kind of/);
  });

  it("is frozen", () => {
    expect(Object.isFrozen(scoped)).toBe(true);
  });
});

describe("isDocSharded against a failing port", () => {
  const document = shardedDocument("BUSY", { "_meta.md": "# t\n" });

  for (const code of ["EBUSY", "EACCES", "EPERM", "EMFILE", "ENFILE", "EIO", "ELOOP"]) {
    it(`refuses to call the directory missing when lstat fails with ${code}`, () => {
      const failing = faultingFiles(files, "kind", (path) => path.endsWith("BUSY.d"), codedError(code));
      expect(() => isDocSharded(failing, document)).toThrow(new RegExp(`cannot determine whether .*\\(${code}\\)`));
    });
  }

  it("says 'unknown error' for a failure with no code at all", () => {
    const failing = faultingFiles(files, "kind", () => true, new Error("no code"));
    expect(() => isDocSharded(failing, document)).toThrow(/unknown error/);
  });

  it("treats a port that THROWS ENOENT or ENOTDIR as absent, like one that returns it", () => {
    for (const code of ["ENOENT", "ENOTDIR"]) {
      const failing = faultingFiles(files, "kind", () => true, codedError(code));
      expect(isDocSharded(failing, document)).toBe(false);
    }
  });

  it("refuses a shard directory that is a link", () => {
    const link: DocShardFiles = { ...files, kind: () => "symlink" };
    expect(() => isDocSharded(link, document)).toThrow(/is a symbolic link — a shard directory must be a real directory/);
  });

  it("refuses something other than a file or directory at the shard directory's name", () => {
    const other: DocShardFiles = { ...files, kind: () => "other" };
    expect(() => isDocSharded(other, document)).toThrow(/exists but is not a directory/);
  });
});

describe("assertRealDocFile and readDocumentFile", () => {
  const file = join(scratch.root, "REAL.md");
  writeFileSync(file, "# real\n");

  it("accepts a real file and reads it", () => {
    expect(() => assertRealDocFile(files, file)).not.toThrow();
    expect(readDocumentFile(files, file)).toBe("# real\n");
  });

  it("refuses an absent path, naming it", () => {
    expect(() => assertRealDocFile(files, join(scratch.root, "NONE.md"))).toThrow(/does not exist/);
  });

  it("refuses a directory", () => {
    expect(() => assertRealDocFile(files, scratch.root)).toThrow(/is not a regular file/);
  });

  it("refuses a link, naming what the path was supposed to be", () => {
    const link: DocShardFiles = { ...files, kind: () => "symlink" };
    expect(() => assertRealDocFile(link, file, "rendered view")).toThrow(/a rendered view must be a real file/);
  });

  it("wraps a failure to classify or to read, keeping the cause", () => {
    const busy = faultingFiles(files, "kind", () => true, codedError("EBUSY"));
    expect(() => assertRealDocFile(busy, file)).toThrow(/cannot be read — EBUSY/);
    const unreadable = faultingFiles(files, "readText", () => true, codedError("EIO"));
    expect(() => readDocumentFile(unreadable, file)).toThrow(/cannot be read — EIO/);
    const thrownString = faultingFiles(files, "readText", () => true, "plain string");
    expect(() => readDocumentFile(thrownString, file)).toThrow(/cannot be read — plain string/);
  });
});

describe("readDocShards against hostile and failing directories", () => {
  it("refuses an empty shard directory rather than reporting an empty document", () => {
    const document = shardedDocument("EMPTY", {});
    expect(() => readDocShards(files, document, PLAN)).toThrow(/holds no \*\.md shards/);
  });

  it("refuses a shard that does not start with its entry, naming the rule", () => {
    const document = shardedDocument("BADSTART", {
      "_meta.md": "# t\n",
      "00010-A-0a0b0c0d.md": "not a heading\n",
    });
    expect(() => readDocShards(files, document, PLAN)).toThrow(/must start with its level-2 heading/);
    const bullets: DocShardPlan = { ...PLAN, entryShape: "bullet" };
    expect(() => readDocShards(files, document, bullets)).toThrow(/must start with its top-level bullet/);
  });

  it("wraps a read that fails after the listing succeeded, with a printable name", () => {
    const document = shardedDocument("UNREADABLE", { "_meta.md": "# t\n", "00010-A-0a0b0c0d.md": "## A\n" });
    const failing = faultingFiles(files, "readText", (path) => path.endsWith(".md"), codedError("EIO"));
    expect(() => readDocShards(failing, document, PLAN)).toThrow(/doc shard "[^"]+" in .*: cannot be read — EIO/);
  });

  it("refuses a shard that is a link, quoting a hostile name instead of printing it raw", () => {
    const document = shardedDocument("LINKED", { "_meta.md": "# t\n" });
    const hostile = "EVIL\u001b[2K\rx.md";
    const listing: DocShardFiles = {
      ...files,
      list: () => [
        { name: "_meta.md", kind: "file" },
        { name: hostile, kind: "symlink" },
      ],
    };
    let message = "";
    try {
      listDocShardNames(listing, document, PLAN);
    } catch (cause) {
      message = (cause as Error).message;
    }
    expect(message).toMatch(/is a symbolic link/);
    expect(message.includes("\u001b")).toBe(false);
    expect(message.includes("\r")).toBe(false);
  });

  it("refuses a subdirectory or other non-file entry instead of skipping what is inside it", () => {
    const document = shardedDocument("NESTED", { "_meta.md": "# t\n" });
    for (const kind of ["directory", "other"] as const) {
      const hostile = "old\u001b[2K";
      const listing: DocShardFiles = {
        ...files,
        list: () => [
          { name: "_meta.md", kind: "file" },
          { name: hostile, kind },
        ],
      };
      let message = "";
      try {
        listDocShardNames(listing, document, PLAN);
      } catch (cause) {
        message = (cause as Error).message;
      }
      expect(message).toMatch(/which is not a file — shards are read only from the directory itself/);
      expect(message.includes("\u001b")).toBe(false);
    }
  });

  it("refuses a link whatever its name, not only one ending in .md", () => {
    const document = shardedDocument("LINK-ANY-NAME", { "_meta.md": "# t\n" });
    const listing: DocShardFiles = {
      ...files,
      list: () => [
        { name: "_meta.md", kind: "file" },
        { name: "old", kind: "symlink" },
      ],
    };
    expect(() => listDocShardNames(listing, document, PLAN)).toThrow(/"old" in .*: is a symbolic link/);
  });

  it("refuses a real subdirectory on disk (negative control through the node port)", () => {
    const document = shardedDocument("NESTED-REAL", { "_meta.md": "# t\n" });
    mkdirSync(join(document.replace(/\.md$/, ".d"), "old"));
    expect(() => listDocShardNames(files, document, PLAN)).toThrow(/holds "old", which is not a file/);
  });

  it("returns null for a document that is not sharded", () => {
    expect(readDocShards(files, join(scratch.root, "NOT-SHARDED.md"), PLAN)).toBeNull();
  });
});

describe("the library touches only what it reads", () => {
  it("reading a sharded document lists one directory and reads only its shards", () => {
    const document = shardedDocument("RECORDED", {
      "_meta.md": "# t\n",
      "00010-A-0a0b0c0d.md": "## A\n",
      "00020-B-0b0c0d0e.md": "## B\n",
    });
    const { files: recorder, calls } = recordingFiles(files);
    readDocShards(recorder, document, PLAN);
    const directory = join(scratch.root, "RECORDED.d");
    for (const call of calls) {
      expect(call.path === directory || call.path.startsWith(directory + (isWindows ? "\\" : "/"))).toBe(true);
    }
    expect(calls.filter((call) => call.operation === "readText")).toHaveLength(3);
    expect(calls.some((call) => ["createText", "replaceText", "removeFile", "makeDirectory"].includes(call.operation))).toBe(false);
  });
});
