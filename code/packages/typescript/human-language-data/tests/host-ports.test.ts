/**
 * HLD01 slice A0a: the port types and the fakes that later slices inject.
 *
 * A fake that lies makes every test built on it worthless, so each scripted
 * fault and each refusal is checked here, with the matching success beside it
 * as the control.
 */
import { readFileSync } from "node:fs";
import ts from "typescript";
import { describe, expect, it } from "vitest";
import type { FsFailure, OwnerReader } from "../src/ports.js";
import { fsFailure, memoryFs } from "./support/fakes/fs.js";
import {
  exited,
  fakeAsyncSpawner,
  fakeSyncSpawner,
  spawnFailed,
} from "./support/fakes/readers.js";
import { fakeReporter } from "./support/fakes/reporter.js";
import { fakeClock, fakeScheduler, fakeTempNames } from "./support/fakes/time.js";

const portsSource = readFileSync(new URL("../src/ports.ts", import.meta.url), "utf8");

/** The errno-style `code` of whatever `action` throws. */
function codeOf(action: () => unknown): string {
  try {
    action();
  } catch (error) {
    return (error as FsFailure).code ?? (error as Error).message;
  }
  return "no error";
}

describe("src/ports.ts", () => {
  it("is types only: nothing survives compilation", () => {
    const emitted = ts.transpileModule(portsSource, {
      compilerOptions: {
        module: ts.ModuleKind.ESNext,
        target: ts.ScriptTarget.ES2022,
        verbatimModuleSyntax: true,
        removeComments: true,
      },
    }).outputText;
    expect(emitted.trim()).toBe("export {};");
  });

  it("pins the five owner readers (shrink-only)", () => {
    const union = /export type OwnerReader =([^;]*);/.exec(portsSource)?.[1] ?? "";
    expect([...union.matchAll(/"([^"]+)"/g)].map((m) => m[1])).toEqual([
      "modality",
      "curriculum-membership",
      "generated-hash",
      "book-generation",
      "mock-evidence",
    ]);
  });
});

describe("fake reporter", () => {
  it("records text exactly, per stream and in order", () => {
    const reporter = fakeReporter();
    reporter.out("a");
    reporter.err("x\n");
    reporter.out("b");
    expect(reporter.text("out")).toBe("ab");
    expect(reporter.text("err")).toBe("x\n");
    expect(reporter.writes.map((w) => w.stream)).toEqual(["out", "err", "out"]);
  });

  it("throws EPIPE on a broken stream only", () => {
    const reporter = fakeReporter({ brokenPipe: ["out"] });
    expect(codeOf(() => reporter.out("lost"))).toBe("EPIPE");
    reporter.err("kept");
    expect(reporter.writes).toEqual([{ stream: "err", text: "kept" }]);
  });
});

describe("fake scheduler, clock and temp names", () => {
  it("fires due tasks in due order, including ones scheduled while firing", () => {
    const scheduler = fakeScheduler();
    const seen: string[] = [];
    scheduler.schedule(20, () => seen.push("late"));
    scheduler.schedule(10, () => {
      seen.push("early");
      scheduler.schedule(5, () => seen.push("nested"));
    });
    scheduler.schedule(50, () => seen.push("not yet"));
    scheduler.advance(30);
    expect(seen).toEqual(["early", "nested", "late"]);
    expect(scheduler.pending().map((t) => t.ms)).toEqual([50]);
  });

  it("does not fire a cancelled task, unless the test forces the race", () => {
    const scheduler = fakeScheduler();
    let fired = 0;
    scheduler.schedule(10, () => fired++).cancel();
    scheduler.advance(100);
    expect(fired).toBe(0);
    scheduler.tasks[0]?.fire();
    expect(fired).toBe(1);
  });

  it("jumps forward and backward", () => {
    const clock = fakeClock(100);
    clock.jump(50);
    expect(clock.nowMs()).toBe(150);
    clock.jump(-100);
    expect(clock.nowMs()).toBe(50);
    expect(fakeClock().nowMs()).toBe(1_000_000);
  });

  it("gives counted or scripted names and never invents one past the script", () => {
    const counted = fakeTempNames();
    expect([counted.next(), counted.next()]).toEqual(["tmp-0", "tmp-1"]);
    const scripted = fakeTempNames(["same", "same"]);
    expect([scripted.next(), scripted.next()]).toEqual(["same", "same"]);
    expect(() => scripted.next()).toThrow("exhausted");
  });
});

describe("fake readers", () => {
  it("answers from the script in order and records request and limits", () => {
    const spawner = fakeSyncSpawner({
      "book-generation": [exited("{}"), exited("part", null), spawnFailed("EACCES")],
    });
    const first = spawner.runReader("book-generation", {}, { timeoutMs: 1 });
    expect(first).toEqual({ kind: "exited", code: 0, stdout: new TextEncoder().encode("{}") });
    expect(spawner.runReader("book-generation", {})).toMatchObject({ code: null });
    expect(spawner.runReader("book-generation", {})).toMatchObject({
      kind: "spawn-failed",
      cause: { code: "EACCES" },
    });
    expect(spawner.calls[0]).toEqual({
      reader: "book-generation",
      request: {},
      limits: { timeoutMs: 1 },
    });
  });

  it("refuses an unscripted call and a reader outside the union", () => {
    expect(() => fakeSyncSpawner().runReader("book-generation", {})).toThrow("no scripted");
    const cast = "shell" as OwnerReader;
    expect(() => fakeSyncSpawner().runReader(cast, {} as never)).toThrow("unknown owner reader");
    expect(() => fakeAsyncSpawner().spawnReader(cast)).toThrow("unknown owner reader");
    expect(() => fakeAsyncSpawner().spawnReader("toString" as OwnerReader)).toThrow("unknown");
  });

  it("lets the test order a child's events; kill does not close it", () => {
    const spawner = fakeAsyncSpawner();
    const events: string[] = [];
    const child = spawner.spawnReader("modality");
    child.onStdout((chunk) => events.push(`stdout ${new TextDecoder().decode(chunk)}`));
    child.onError((cause) => events.push(`error ${cause.message}`));
    child.onClose((code) => events.push(`close ${code}`));
    child.send({ language: "xx", names: ["a"] });
    expect(() => child.send({ language: "xx", names: [] })).toThrow("already closed");

    const driven = spawner.children[0];
    driven?.emitStdout("{");
    driven?.emitError(new Error("boom"));
    child.kill("SIGKILL");
    expect(events).toEqual(["stdout {", "error boom"]);
    driven?.emitClose(null);
    expect(events.at(-1)).toBe("close null");
    expect(driven?.kills).toEqual(["SIGKILL"]);
    expect(driven?.sent).toEqual([{ language: "xx", names: ["a"] }]);
    expect(driven?.reader).toBe("modality");
  });
});

describe("fake filesystem: reading", () => {
  function tree() {
    const fs = memoryFs();
    fs.addFile("/c/a.txt", "héllo");
    fs.addSymlink("/c/link", "/outside");
    fs.addSymlink("/c/rel", "a.txt");
    fs.addFile("/outside/s.txt", "secret");
    fs.addOther("/c/pipe");
    return fs;
  }

  it("reads, stats, lists and resolves", () => {
    const fs = tree();
    const read = fs.readFs();
    expect(read.readText("/c/a.txt")).toBe("héllo");
    expect(read.readBytes("/c/rel")).toEqual(new TextEncoder().encode("héllo"));
    expect(read.lstat("/c/link").kind).toBe("symlink");
    expect(read.stat("/c/link").kind).toBe("dir");
    expect(read.stat("/c/a.txt")).toEqual({ kind: "file", size: 6, mtimeMs: 0 });
    expect(read.lstat("/c/rel").size).toBe(5);
    expect(read.list("/c").map((e) => `${e.name}:${e.kind}`)).toEqual([
      "a.txt:file",
      "link:symlink",
      "pipe:other",
      "rel:symlink",
    ]);
    expect(read.realPath("/c/link/s.txt")).toBe("/outside/s.txt");
    // ".." after a link is the parent of the link's target, as on POSIX.
    expect(read.realPath("/c/link/../c/a.txt")).toBe("/c/a.txt");
    expect(read.realPath("/")).toBe("/");
    expect(read.realPath("/c/..")).toBe("/");
    expect(read.realPath("/c/link/..")).toBe("/");
    expect(read.realPath("/c/a.txt/")).toBe("/c/a.txt");
    expect(read.stat("/c/./").kind).toBe("dir");
  });

  it("returns copies, so a core cannot edit a file by holding its bytes", () => {
    const fs = tree();
    fs.readFs().readBytes("/c/a.txt")[0] = 0;
    expect(fs.readFs().readText("/c/a.txt")).toBe("héllo");
  });

  it("fails with the right errno", () => {
    const read = tree().readFs();
    expect(codeOf(() => read.readText("/c/missing"))).toBe("ENOENT");
    expect(codeOf(() => read.readText("/no/such/dir"))).toBe("ENOENT");
    expect(codeOf(() => read.readText("/c/a.txt/x"))).toBe("ENOTDIR");
    expect(codeOf(() => read.readText("/c"))).toBe("EISDIR");
    expect(codeOf(() => read.readText("/c/pipe"))).toBe("EIO");
    expect(codeOf(() => read.list("/c/a.txt"))).toBe("ENOTDIR");
    expect(codeOf(() => read.realPath("/c/missing"))).toBe("ENOENT");
    expect(() => read.readText("relative")).toThrow("not absolute");
  });

  it("stops a link loop", () => {
    const fs = memoryFs();
    fs.addSymlink("/a", "/b");
    fs.addSymlink("/b", "/a");
    expect(codeOf(() => fs.readFs().stat("/a"))).toBe("ELOOP");
  });

  it("serves the async port from the same tree", async () => {
    const fs = tree();
    await expect(fs.asyncReadFs().readText("/c/a.txt")).resolves.toBe("héllo");
    await expect(fs.asyncReadFs().readText("/c/no")).rejects.toMatchObject({ kind: "NotFound" });
  });

  it("hands each view only its own methods", () => {
    const fs = memoryFs();
    expect(Object.keys(fs.readFs()).sort()).toEqual(
      ["list", "lstat", "readBytes", "readText", "realPath", "stat"],
    );
    expect(Object.keys(fs.writeFs()).sort()).toEqual(["makeDir", "removeFile", "writeText"]);
    expect(Object.keys(fs.renameFs())).toEqual(["rename"]);
    expect(Object.keys(fs.treeRemoveFs())).toEqual(["removeTree"]);
    expect(Object.keys(fs.tempDirFs())).toEqual(["makeTempDir"]);
  });
});

describe("fake filesystem: writing", () => {
  it("writes, makes, renames and removes", () => {
    let now = 5;
    const fs = memoryFs({ nowMs: () => now });
    const write = fs.writeFs();
    write.makeDir("/w");
    write.makeDir("/w/deep/er", { recursive: true });
    write.writeText("/w/f", "1");
    now = 9;
    write.writeText("/w/f", "2");
    expect(fs.readFs().readText("/w/f")).toBe("2");
    expect(fs.readFs().stat("/w/f").mtimeMs).toBe(9);
    fs.renameFs().rename("/w/f", "/w/g");
    fs.renameFs().rename("/w/g", "/w/g");
    write.makeDir("/w/empty");
    fs.renameFs().rename("/w/deep", "/w/empty");
    write.removeFile("/w/g");
    fs.treeRemoveFs().removeTree("/w/empty");
    expect(Object.keys(fs.snapshot("/w"))).toEqual(["/w"]);
  });

  it("follows a link on a plain write but never on an exclusive one", () => {
    const fs = memoryFs();
    fs.addFile("/outside/t", "old");
    fs.addSymlink("/w/l", "/outside/t");
    fs.addSymlink("/w/dangling", "/outside/none");
    const write = fs.writeFs();
    const before = fs.snapshot("/outside");
    expect(codeOf(() => write.writeText("/w/l", "new", { exclusive: true }))).toBe("EEXIST");
    expect(codeOf(() => write.writeText("/w/dangling", "x", { exclusive: true }))).toBe("EEXIST");
    expect(fs.snapshot("/outside")).toEqual(before);
    // The control: without `exclusive` the fake really does write through.
    write.writeText("/w/l", "new", { exclusive: false });
    expect(fs.readFs().readText("/outside/t")).toBe("new");
    write.removeFile("/w/l");
    expect(fs.readFs().readText("/outside/t")).toBe("new");
  });

  it("refuses the same writes a real filesystem would", () => {
    const fs = memoryFs();
    fs.addFile("/w/file", "x");
    fs.addFile("/w/dir/inner", "y");
    fs.addDir("/w/empty");
    const write = fs.writeFs();
    const rename = fs.renameFs();
    expect(codeOf(() => write.writeText("/w/dir", "x"))).toBe("EISDIR");
    expect(codeOf(() => write.writeText("/w/none/f", "x"))).toBe("ENOENT");
    expect(codeOf(() => write.makeDir("/w/file"))).toBe("EEXIST");
    expect(codeOf(() => write.makeDir("/w/file/sub", { recursive: true }))).toBe("ENOTDIR");
    expect(codeOf(() => write.removeFile("/w/dir"))).toBe("EISDIR");
    expect(codeOf(() => write.removeFile("/w/none"))).toBe("ENOENT");
    expect(codeOf(() => rename.rename("/w/none", "/w/x"))).toBe("ENOENT");
    expect(codeOf(() => rename.rename("/w/file", "/w/empty"))).toBe("EISDIR");
    expect(codeOf(() => rename.rename("/w/empty", "/w/dir"))).toBe("ENOTEMPTY");
    expect(codeOf(() => rename.rename("/w/empty", "/w/file"))).toBe("ENOTDIR");
    expect(codeOf(() => rename.rename("/w/dir", "/w/dir/sub"))).toBe("EINVAL");
    expect(codeOf(() => fs.treeRemoveFs().removeTree("/w/none"))).toBe("ENOENT");
  });

  it("makes distinct temp directories and skips a taken name", () => {
    const fs = memoryFs();
    fs.addDir("/t/s-0");
    const temp = fs.tempDirFs();
    expect([temp.makeTempDir("/t/s-"), temp.makeTempDir("/t/s-")]).toEqual(["/t/s-1", "/t/s-2"]);
  });
});

describe("fake filesystem: scripted faults", () => {
  it("throws the scripted kind for the matching operation, a counted number of times", () => {
    const fs = memoryFs();
    fs.addFile("/a", "1");
    fs.addFile("/b", "2");
    fs.fail("readText", "PermissionDenied", { path: "/a" });
    fs.fail("stat", "Busy", { times: 2 });
    const read = fs.readFs();
    expect(read.readText("/b")).toBe("2");
    expect(codeOf(() => read.readText("/a"))).toBe("EACCES");
    expect(read.readText("/a")).toBe("1");
    expect(codeOf(() => read.stat("/a"))).toBe("EBUSY");
    expect(codeOf(() => read.stat("/b"))).toBe("EBUSY");
    expect(read.stat("/b").kind).toBe("file");
    expect(fsFailure("Io", "/z")).toMatchObject({ kind: "Io", code: "EIO" });
    expect(fs.calls[0]).toEqual({ op: "readText", path: "/b" });
  });

  it("plants a link between a check and the write", () => {
    const fs = memoryFs();
    fs.addDir("/w");
    fs.addFile("/outside/t", "old");
    fs.before("writeText", () => fs.addSymlink("/w/out", "/outside/t"), "/w/out");
    expect(codeOf(() => fs.readFs().lstat("/w/out"))).toBe("ENOENT");
    const write = fs.writeFs();
    expect(codeOf(() => write.writeText("/w/out", "new", { exclusive: true }))).toBe("EEXIST");
    expect(fs.readFs().readText("/outside/t")).toBe("old");
  });
});
