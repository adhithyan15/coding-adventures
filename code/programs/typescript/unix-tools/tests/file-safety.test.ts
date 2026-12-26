/**
 * file-safety.test.ts -- the safety contract of cp, mv, chmod, chown and split
 * (code/specs/unix-tools-roadmap.md, issue #23066), one CWE at a time.
 *
 * Real links and real files do most of the work. Where the danger is *timing*
 * or a device we do not have, `faulty` wraps the injected `SafeFs` and runs a
 * hook just before a chosen call: it swaps a file for a link, or makes
 * `rename` fail as it would across filesystems.
 */

import { afterEach, beforeEach, describe, expect, it } from "vitest";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { copyFile, copyMultiple, type CopyOptions } from "../src/cp.js";
import { moveFile, moveMultiple, type MoveOptions } from "../src/mv.js";
import { calculateMode, chmodFile, chmodRecursive } from "../src/chmod.js";
import { chownFile, chownRecursive, parseOwnerSpec } from "../src/chown.js";
import { parseCount, planChunks, readInput, writeChunks } from "../src/split.js";
import { createNodeFs } from "../src/node-safe-fs.js";
import { splitOperand, type Dir, type SafeFs } from "../src/safe-fs.js";
import { unsupportedOption } from "../src/unix-parser.js";

const linux = process.platform === "linux";
const real = linux ? createNodeFs("linux") : (undefined as never);

type Hook = (method: keyof Dir, args: unknown[]) => void;

/** A fault-injecting `SafeFs`: `hook` runs before every `Dir` call. */
function faulty(hook: Hook, chownError?: () => Error): SafeFs {
  const inner = new WeakMap<Dir, Dir>();
  const wrap = (dir: Dir): Dir => {
    const out = {} as Record<string, unknown>;
    for (const [key, method] of Object.entries(dir) as Array<[keyof Dir, Function]>) {
      out[key] = (...args: unknown[]) => {
        hook(key, args);
        if (chownError && key === "chownLink") throw chownError();
        const result = method(...args.map((a) => inner.get(a as Dir) ?? a));
        if (key === "openDir" || key === "parent") return wrap(result);
        if (key !== "pin") return result;
        const chown = chownError ? () => { throw chownError(); } : result.chown;
        return { ...result, chown, openDir: () => wrap(result.openDir()) };
      };
    }
    inner.set(out as unknown as Dir, dir);
    return out as unknown as Dir;
  };
  return { openDir: (p) => wrap(real.openDir(p)) };
}

/** A hook that runs `act` once, at the first matching call. */
function once(method: keyof Dir, name: string, act: () => void): Hook {
  let done = false;
  return (m, args) => {
    if (done || m !== method || args[0] !== name) return;
    done = true;
    act();
  };
}

/**
 * Make the first `rename` fail as it does across filesystems. The second one,
 * out of the staging directory, is on one device and works.
 */
function crossDevice(also: Hook = () => {}): Hook {
  let failed = false;
  return (method, args) => {
    also(method, args);
    if (method !== "rename" || failed) return;
    failed = true;
    throw Object.assign(new Error("cross-device link"), { code: "EXDEV" });
  };
}

let tmp: string;
const at = (name: string) => `${tmp}/${name}`;
const write = (name: string, text: string) => fs.writeFileSync(at(name), text);
const read = (name: string) => fs.readFileSync(at(name), "utf-8");
const mkdir = (name: string) => fs.mkdirSync(at(name), { recursive: true });
const link = (target: string, name: string) => fs.symlinkSync(target, at(name));
const mode = (name: string) => fs.statSync(at(name)).mode & 0o7777;
const there = (name: string) => fs.existsSync(at(name));

const cp = (extra: Partial<CopyOptions> = {}): CopyOptions => ({
  force: false, noClobber: false, recursive: false, verbose: false, ...extra,
});
const mv = (extra: Partial<MoveOptions> = {}): MoveOptions => ({
  force: false, noClobber: false, verbose: false, update: false, ...extra,
});
const ch = { recursive: true, verbose: false, changes: false, silent: false };
const own = { ...ch, noDereference: false };

beforeEach(() => {
  tmp = fs.mkdtempSync(path.join(os.tmpdir(), "file-safety-"));
  // The victim: nothing any tool does may touch it.
  mkdir("outside");
  write("outside/secret", "secret");
  fs.chmodSync(at("outside/secret"), 0o600);
});

afterEach(() => {
  fs.rmSync(tmp, { recursive: true, force: true });
});

const untouched = () => {
  expect(read("outside/secret")).toBe("secret");
  expect(mode("outside/secret")).toBe(0o600);
  expect(fs.readdirSync(at("outside"))).toEqual(["secret"]);
  if (linux) expect(fs.statSync(at("outside/secret")).uid).toBe(process.getuid!());
};

describe("rules that need no filesystem", () => {
  it("CWE-22: cuts operands without normalising them", () => {
    expect(splitOperand("link/../x")).toEqual({ parent: "link/..", name: "x", mustBeDir: false });
    expect(splitOperand("d/..")).toMatchObject({ parent: "d/..", name: "." });
    expect(splitOperand("d/a/")).toEqual({ parent: "d", name: "a", mustBeDir: true });
    expect(splitOperand("/")).toMatchObject({ parent: "/", name: "." });
    expect(splitOperand("/a")).toMatchObject({ parent: "/", name: "a" });
    expect(() => splitOperand("")).toThrow(/empty/);
  });

  it("CWE-88: matches numbers whole", () => {
    for (const bad of ["12abc", "0x10", "-1", "1e3", " 1", "4294967295", ""]) {
      expect(() => parseOwnerSpec(`${bad}:0`.replace(/^:0$/, "x"))).toThrow(/invalid/);
    }
    expect(parseOwnerSpec("4294967294").uid).toBe(4294967294);
    for (const bad of ["0", "-1", "2x", "1.5", ""]) {
      expect(() => parseCount(bad, "count")).toThrow(/invalid count/);
    }
  });

  it("CWE-22: refuses a split suffix with a slash, and counts below one", () => {
    const suffix = { suffixLength: 2, numeric: false, hex: false, additionalSuffix: "" };
    const data = Buffer.from("a\n");
    expect(() => planChunks(data, {}, "x", { ...suffix, additionalSuffix: "/../e" })).toThrow(/separator/);
    expect(() => planChunks(data, {}, "x", { ...suffix, suffixLength: 0 })).toThrow(/suffix length/);
    expect(() => planChunks(data, { lines: 0 }, "x", suffix)).toThrow(/number of lines/);
    expect(() => planChunks(data, { bytes: "0K" }, "x", suffix)).toThrow(/number of bytes/);
    expect(() => planChunks(data, { number: "-2" }, "x", suffix)).toThrow(/number of chunks/);
  });

  it("splits bytes that are not UTF-8 unchanged, adding no newline", () => {
    const suffix = { suffixLength: 2, numeric: false, hex: false, additionalSuffix: "" };
    const data = Buffer.from([0xff, 0x0a, 0xfe]);
    const chunks = planChunks(data, { lines: 1 }, "x", suffix);
    expect(Buffer.concat(chunks.map(([, bytes]) => bytes))).toEqual(data);
  });

  it("applies the umask only to a mode with no ugoa", () => {
    expect(calculateMode("+w", 0o444, false, 0o022)).toBe(0o644);
    expect(calculateMode("a+w", 0o444, false, 0o022)).toBe(0o666);
    expect(calculateMode("755", 0o2700, true)).toBe(0o2755);
    expect(calculateMode("755", 0o4700, false)).toBe(0o755);
  });

  it("names the unsupported option that was typed", () => {
    expect(unsupportedOption(new Set(["interactive"]), { interactive: "-i" })).toMatch(/-i is not/);
    expect(unsupportedOption(new Set(["force"]), { interactive: "-i" })).toBeNull();
  });

  it("refuses to exist where the safe operations do not", () => {
    for (const platform of ["darwin", "win32"]) {
      expect(() => createNodeFs(platform)).toThrow(/not supported/);
    }
  });
});

describe.runIf(linux)("cp", () => {
  it("CWE-73: same file, by name, hard link or symlink, is never truncated", () => {
    write("a", "data");
    fs.linkSync(at("a"), at("hard"));
    link("a", "soft");
    for (const force of [false, true]) {
      for (const [src, dst] of [["a", "a"], ["a", "hard"], ["a", "soft"], ["soft", "a"]]) {
        expect(() => copyFile(real, at(src), at(dst), cp({ force }))).toThrow(/same file/);
      }
    }
    expect(read("a")).toBe("data");
  });

  it("CWE-73: refuses a directory into itself, directly or through a link", () => {
    mkdir("d/sub");
    write("d/f", "f");
    link("d/sub", "alias");
    for (const dst of ["d/new", "d/sub", "alias"]) {
      expect(() => copyFile(real, at("d"), at(dst), cp({ recursive: true }))).toThrow(/into itself/);
    }
    expect(fs.readdirSync(at("d/sub"))).toEqual([]);
    expect(fs.readdirSync(at("d")).sort()).toEqual(["f", "sub"]);
  });

  it("CWE-73: `cp -Rf proj/out/proj .` deletes nothing", () => {
    mkdir("proj/out/proj");
    write("proj/keep", "keep");
    for (const force of [false, true]) {
      expect(() =>
        copyFile(real, at("proj/out/proj"), tmp, cp({ recursive: true, force })),
      ).toThrow(/overlap/);
    }
    expect(read("proj/keep")).toBe("keep");
  });

  it("merges with -Rf; files already in the destination stay", () => {
    mkdir("src");
    mkdir("dest");
    write("src/new", "new");
    write("dest/old", "old");
    copyFile(real, at("src/."), at("dest"), cp({ recursive: true, force: true }));
    expect(fs.readdirSync(at("dest")).sort()).toEqual(["new", "old"]);
  });

  it("CWE-59: does not write through a symlink at the destination", () => {
    write("a", "attack");
    link(at("outside/secret"), "file-link");
    expect(() => copyFile(real, at("a"), at("file-link"), cp({ force: true }))).toThrow(/symbolic link/);
    mkdir("src/sub");
    write("src/sub/secret", "attack");
    mkdir("dest/src");
    link(at("outside"), "dest/src/sub");
    expect(() => copyFile(real, at("src"), at("dest"), cp({ recursive: true }))).toThrow(/non-directory/);
    untouched();
  });

  it("CWE-59: -R copies links as links, relative text unchanged", () => {
    mkdir("src");
    link("../outside/secret", "src/rel");
    link(at("outside"), "src/dir");
    copyFile(real, at("src"), at("out"), cp({ recursive: true }));
    expect(fs.readlinkSync(at("out/rel"))).toBe("../outside/secret");
    expect(fs.lstatSync(at("out/dir")).isSymbolicLink()).toBe(true);
    untouched();
  });

  it("CWE-367: a destination swapped for a link just before the open is refused", () => {
    write("a", "attack");
    write("b", "old");
    const racing = faulty(once("openWrite", "b", () => {
      fs.unlinkSync(at("b"));
      link(at("outside/secret"), "b");
    }));
    expect(() => copyFile(racing, at("a"), at("b"), cp())).toThrow(/b/);
    untouched();
  });

  it("CWE-367: -R refuses a destination directory swapped for a link", () => {
    mkdir("src/sub");
    write("src/sub/secret", "attack");
    mkdir("dest/sub");
    let pins = 0;
    const racing = faulty((method, args) => {
      // The first pin of "sub" is the source; the second is the destination.
      if (method !== "pin" || args[0] !== "sub" || ++pins !== 2) return;
      fs.rmdirSync(at("dest/sub"));
      link(at("outside"), "dest/sub");
    });
    expect(() => copyFile(racing, at("src/."), at("dest"), cp({ recursive: true }))).toThrow(/sub/);
    expect(pins).toBe(2);
    untouched();
  });

  it("negative control: the same swap redirects a path-based copy", () => {
    write("a", "attack");
    write("b", "old");
    expect(fs.lstatSync(at("b")).isSymbolicLink()).toBe(false); // the check...
    fs.unlinkSync(at("b"));
    link(at("outside/secret"), "b");
    fs.copyFileSync(at("a"), at("b")); // ...and the use
    expect(read("outside/secret")).toBe("attack");
  });

  it("CWE-367: a destination swapped for the source is caught on the open files", () => {
    write("a", "data");
    write("b", "old");
    const racing = faulty(once("openWrite", "b", () => {
      fs.unlinkSync(at("b"));
      fs.linkSync(at("a"), at("b"));
    }));
    expect(() => copyFile(racing, at("a"), at("b"), cp())).toThrow(/same file/);
    expect(read("a")).toBe("data");
  });

  it("does not let a second source overwrite the first one's copy", () => {
    mkdir("x");
    mkdir("y");
    mkdir("d");
    write("x/f", "first");
    write("y/f", "second");
    expect(() => copyMultiple(real, [at("x/f"), at("y/f")], at("d"), cp())).toThrow(/just-created/);
    expect(read("d/f")).toBe("first");
  });

  it("gives a new file the source's bits less the umask, never set-id", () => {
    write("a", "a");
    fs.chmodSync(at("a"), 0o4777);
    copyFile(real, at("a"), at("b"), cp({ umask: 0o027 }));
    expect(mode("b")).toBe(0o750);
  });

  it("honours -u, -T and a trailing slash", () => {
    write("a", "a");
    write("b", "newer");
    fs.utimesSync(at("a"), 1, 1);
    copyFile(real, at("a"), at("b"), cp({ update: true }));
    expect(read("b")).toBe("newer");
    mkdir("d");
    expect(() => copyFile(real, at("a"), at("d"), cp({ noTargetDirectory: true }))).toThrow();
    expect(() => copyFile(real, at("a"), at("missing/"), cp())).toThrow(/not a directory/);
    expect(() => copyFile(real, at("a/"), at("c"), cp())).toThrow();
  });
});

describe.runIf(linux)("copying or moving a link over what it points to", () => {
  it("CWE-59: is refused, so the data is not replaced by a self-loop", () => {
    write("t", "data");
    link("t", "l");
    expect(() => moveFile(real, at("l"), at("t"), mv())).toThrow(/same file/);
    expect(() => moveFile(real, at("t"), at("l"), mv())).toThrow(/same file/);
    expect(() => copyFile(real, at("l"), at("t"), cp({ noDereference: true }))).toThrow(/same file/);
    expect([read("t"), fs.readlinkSync(at("l"))]).toEqual(["data", "t"]);
  });
});

describe.runIf(linux)("cp -f and special files", () => {
  it("unlinks only an entry it cannot open, then writes a new file", () => {
    write("a", "new");
    write("b", "old");
    fs.linkSync(at("b"), at("b2"));
    const denied = () =>
      faulty(once("openWrite", "b", () => {
        throw Object.assign(new Error("denied"), { code: "EACCES" });
      }));
    expect(() => copyFile(denied(), at("a"), at("b"), cp())).toThrow("denied");
    copyFile(denied(), at("a"), at("b"), cp({ force: true }));
    expect([read("b"), read("b2")]).toEqual(["new", "old"]);
  });

  it("refuses a device instead of reading it", () => {
    expect(() => copyFile(real, "/dev/null", at("x"), cp())).toThrow(/not a regular file/);
  });
});

describe.runIf(linux)("copying over what is already there", () => {
  const recursive = cp({ recursive: true });

  it("replaces a file or link with a link, never a directory", () => {
    mkdir("src");
    link("elsewhere", "src/l");
    for (const [dest, setup] of [
      ["over-file", () => write("over-file/l", "x")],
      ["over-link", () => link("old", "over-link/l")],
    ] as const) {
      mkdir(dest);
      setup();
      copyFile(real, at("src/."), at(dest), recursive);
      expect(fs.readlinkSync(at(`${dest}/l`))).toBe("elsewhere");
    }
    mkdir("over-dir/l");
    expect(() => copyFile(real, at("src/."), at("over-dir"), recursive)).toThrow(/with non-directory/);
    write("over-file2", "keep");
    mkdir("keep");
    write("keep/l", "keep");
    copyFile(real, at("src/."), at("keep"), cp({ recursive: true, noClobber: true }));
    expect(read("keep/l")).toBe("keep");
  });

  it("will not put a directory over a file, nor copy a socket-like entry", () => {
    mkdir("src/d");
    mkdir("dest");
    write("dest/d", "file");
    expect(() => copyFile(real, at("src/."), at("dest"), recursive)).toThrow(/non-directory/);
    expect(read("dest/d")).toBe("file");
    expect(() => copyFile(real, "/dev/null", at("n"), recursive)).toThrow(/not a regular file/);
  });

  it("will not overwrite a directory with a file", () => {
    write("f", "f");
    mkdir("dest/f");
    expect(() => copyFile(real, at("f"), at("dest"), cp())).toThrow(/not a regular file/);
  });

  it("keeps going without the owner, but drops set-id bits", () => {
    write("moved", "x");
    fs.chmodSync(at("moved"), 0o4755);
    // As an unprivileged user moving another's file: chown is not permitted.
    const denied = () => Object.assign(new Error("not permitted"), { code: "EPERM" });
    moveFile(faulty(crossDevice(), denied), at("moved"), at("dest"), mv());
    expect(mode("dest")).toBe(0o755);
    link("target", "l");
    moveFile(faulty(crossDevice(), denied), at("l"), at("l2"), mv());
    expect(fs.readlinkSync(at("l2"))).toBe("target");
  });
});

describe.runIf(linux)("mv", () => {
  it("CWE-73: refuses the same file, and a directory into itself", () => {
    write("a", "a");
    fs.linkSync(at("a"), at("hard"));
    link("a", "soft");
    for (const dst of ["a", "hard", "soft"]) {
      expect(() => moveFile(real, at("a"), at(dst), mv({ force: true }))).toThrow(/same file/);
    }
    mkdir("d/sub");
    expect(() => moveFile(real, at("d"), at("d/sub"), mv())).toThrow(/subdirectory of itself/);
    expect(() => moveFile(real, at("d/."), at("e"), mv())).toThrow(/busy/);
    expect(read("a")).toBe("a");
  });

  it("CWE-59: replaces a destination link rather than writing through it", () => {
    write("a", "new");
    link(at("outside/secret"), "b");
    moveFile(real, at("a"), at("b"), mv());
    expect(read("b")).toBe("new");
    untouched();
  });

  it("CWE-367: -n keeps a file that appears after the check", () => {
    write("a", "mine");
    const racing = faulty(once("link", "a", () => write("b", "theirs")));
    expect(() => moveFile(racing, at("a"), at("b"), mv({ noClobber: true }))).toThrow(/exists/);
    expect(read("a")).toBe("mine");
    expect(read("b")).toBe("theirs");
  });

  it("moves with -n when nothing is in the way", () => {
    write("a", "a");
    moveFile(real, at("a"), at("b"), mv({ noClobber: true }));
    expect([there("a"), read("b")]).toEqual([false, "a"]);
  });

  it("does not lose a source to a second one of the same name", () => {
    mkdir("x");
    mkdir("y");
    mkdir("d");
    write("x/f", "first");
    write("y/f", "second");
    expect(() => moveMultiple(real, [at("x/f"), at("y/f")], at("d"), mv())).toThrow(/just-created/);
    expect([read("d/f"), read("y/f")]).toEqual(["first", "second"]);
  });

  it("across devices keeps links, modes and times, and writes through no link", () => {
    mkdir("moved/sub");
    write("moved/sub/f", "f");
    fs.chmodSync(at("moved/sub/f"), 0o640);
    fs.utimesSync(at("moved/sub/f"), 1000, 1000);
    link("../outside/secret", "moved/rel");
    const calls: string[] = [];
    moveFile(faulty(crossDevice((m) => calls.push(m))), at("moved"), at("dest"), mv());
    expect(calls.filter((m) => m === "rename")).toHaveLength(2);
    expect(there("moved")).toBe(false);
    expect(fs.readlinkSync(at("dest/rel"))).toBe("../outside/secret");
    expect(mode("dest/sub/f")).toBe(0o640);
    expect(fs.statSync(at("dest/sub/f")).mtimeMs).toBe(1_000_000);
    expect(fs.readdirSync(tmp).sort()).toEqual(["dest", "outside"]);
    untouched();

    write("f", "new");
    link(at("outside/secret"), "l");
    moveFile(faulty(crossDevice()), at("f"), at("l"), mv());
    expect(read("l")).toBe("new");
    untouched();
  });

  it("across devices moves a read-only directory", () => {
    // Empty, so that removing the source needs no write permission inside it.
    mkdir("moved");
    fs.chmodSync(at("moved"), 0o500);
    moveFile(faulty(crossDevice()), at("moved"), at("dest"), mv());
    expect([mode("dest"), there("moved")]).toEqual([0o500, false]);
  });

  it("across devices, a failure leaves the source and no staging directory", () => {
    mkdir("moved");
    write("moved/a", "a");
    const failing = faulty(crossDevice((method) => {
      if (method === "openWrite") throw new Error("disk full");
    }));
    expect(() => moveFile(failing, at("moved"), at("dest"), mv())).toThrow(/disk full/);
    expect(read("moved/a")).toBe("a");
    expect(fs.readdirSync(tmp).sort()).toEqual(["moved", "outside"]);
  });

  it("across devices, a file added during the copy is not removed", () => {
    mkdir("moved");
    write("moved/a", "a");
    // After the copy is published, just before the source is removed.
    const racing = faulty(crossDevice(once("rmdir", ".mv-staging-0", () => write("moved/late", "late"))));
    expect(() => moveFile(racing, at("moved"), at("dest"), mv())).toThrow(/not empty/);
    expect(read("moved/late")).toBe("late");
    expect(read("dest/a")).toBe("a");
  });
});

describe.runIf(linux)("chmod and chown", () => {
  beforeEach(() => {
    mkdir("tree/sub");
    write("tree/sub/f", "f");
    link(at("outside"), "tree/dir-link");
    link(at("outside/secret"), "tree/file-link");
  });

  it("CWE-59: chmod -R skips every link inside the tree", () => {
    const results = chmodRecursive(real, at("tree"), "777", ch);
    expect(results.map((r) => path.basename(r.filePath)).sort()).toEqual(["f", "sub", "tree"]);
    untouched();
  });

  it("CWE-367: chmod -R is not redirected by a directory swapped mid-walk", () => {
    const racing = faulty(once("pin", "f", () => {
      fs.renameSync(at("tree/sub"), at("tree/gone"));
      mkdir("decoy");
      link(at("outside/secret"), "decoy/f");
      link(at("decoy"), "tree/sub");
    }));
    chmodRecursive(racing, at("tree"), "700", ch);
    expect(mode("tree/gone/f")).toBe(0o700);
    untouched();
  });

  it("negative control: following links would have changed the victim", () => {
    fs.chmodSync(at("tree/file-link"), 0o777);
    expect(mode("outside/secret")).toBe(0o777);
  });

  it("follows a link named on the command line, as GNU does", () => {
    write("t", "t");
    link("t", "l");
    chmodFile(real, at("l"), "700", ch);
    expect(mode("t")).toBe(0o700);
    expect(() => chmodFile(real, at("t/"), "700", ch)).toThrow();
  });

  it("can restore permission to a file nobody may open", () => {
    write("locked", "x");
    fs.chmodSync(at("locked"), 0);
    chmodFile(real, at("locked"), "u+r", ch);
    expect(mode("locked")).toBe(0o400);
  });

  it("reports a failing entry to the caller and carries on", () => {
    const errors: unknown[] = [];
    const failing = faulty((method, args) => {
      if (method === "pin" && args[0] === "sub") throw new Error("boom");
    });
    chmodRecursive(failing, at("tree"), "700", ch, (err) => errors.push(err));
    expect(errors).toHaveLength(1);
    expect(() => chmodRecursive(failing, at("tree"), "700", ch)).toThrow("boom");
  });

  it("chown reports an unreadable directory rather than skipping it quietly", () => {
    const failing = faulty((method) => {
      if (method === "list") throw new Error("denied");
    });
    const results = chownRecursive(failing, at("tree"), { uid: null, gid: null }, own);
    expect(results.at(-1)).toMatchObject({ error: true, message: expect.stringContaining("denied") });
  });

  it("chown carries on past an entry it cannot reach", () => {
    const failing = faulty((method, args) => {
      if (method === "pin" && args[0] === "sub") throw new Error("gone");
    });
    const results = chownRecursive(failing, at("tree"), { uid: null, gid: null }, own);
    expect(results.filter((r) => r.error)).toHaveLength(1);
    expect(results).toHaveLength(4);
  });

  /**
   * The real filesystem, except that `chown` is recorded and not performed:
   * giving a file away needs root, but *which* file would be given away does
   * not depend on who is asking.
   */
  const recording = (): { safeFs: SafeFs; chowned: bigint[] } => {
    const chowned: bigint[] = [];
    const record = (dir: Dir): Dir => ({
      ...dir,
      list: () => dir.list(),
      pin: (name, follow) => {
        const pinned = dir.pin(name, follow);
        return {
          ...pinned,
          chown: () => void chowned.push(pinned.info().ino),
          openDir: () => record(pinned.openDir()),
        };
      },
    });
    return { safeFs: { openDir: (p) => record(real.openDir(p)) }, chowned };
  };
  const ino = (name: string) => fs.lstatSync(at(name), { bigint: true }).ino;
  const someone = { uid: 4321, gid: null };

  it("CWE-59: chown -R changes links themselves, never their targets", () => {
    const { safeFs, chowned } = recording();
    chownRecursive(safeFs, at("tree"), someone, own);
    expect(chowned.sort()).toEqual(
      ["tree", "tree/sub", "tree/sub/f", "tree/dir-link", "tree/file-link"].map(ino).sort(),
    );
    expect(chowned).not.toContain(ino("outside/secret"));
  });

  it("CWE-59: chown -R does not follow a link named on the command line", () => {
    link("tree", "top");
    const { safeFs, chowned } = recording();
    chownRecursive(safeFs, at("top"), someone, own);
    expect(chowned).toEqual([ino("top")]);
  });

  it("chown follows a link operand unless -h", () => {
    write("t", "t");
    link("t", "l");
    const { safeFs, chowned } = recording();
    chownFile(safeFs, at("l"), someone, { ...own, noDereference: true });
    chownFile(safeFs, at("l"), someone, own);
    expect(chowned).toEqual([ino("l"), ino("t")]);
  });

  it("the adapter's chown of a held link stops at the link", () => {
    write("t", "t");
    link("t", "l");
    const times = () => [fs.lstatSync(at("l"), { bigint: true }).ctimeNs, fs.statSync(at("t"), { bigint: true }).ctimeNs];
    const [linkBefore, targetBefore] = times();
    // Longer than the kernel's coarse timestamp step, so a change shows.
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50);
    const dir = real.openDir(tmp);
    const pinned = dir.pin("l", false);
    // To our own ids: allowed for anyone, and still moves the change time.
    pinned.chown(process.getuid!(), process.getgid!());
    pinned.close();
    dir.close();
    const [linkAfter, targetAfter] = times();
    expect(linkAfter).toBeGreaterThan(linkBefore);
    expect(targetAfter).toBe(targetBefore);
  });
});

describe.runIf(linux)("split", () => {
  const suffix = { suffixLength: 2, numeric: false, hex: false, additionalSuffix: "" };
  const split = (input: string, prefix: string, safeFs: SafeFs = real) => {
    const read_ = readInput(safeFs, input);
    writeChunks(safeFs, read_, planChunks(read_.content, { lines: 1 }, prefix, suffix), 0o022);
  };

  it("writes the chunks", () => {
    write("in", "1\n2\n");
    split(at("in"), at("x"));
    expect([read("xaa"), read("xab"), mode("xaa")]).toEqual(["1\n", "2\n", 0o644]);
  });

  it("CWE-73: never overwrites its input, and writes nothing first", () => {
    write("xab", "1\n2\n");
    expect(() => split(at("xab"), at("x"))).toThrow(/overwrite input/);
    expect(read("xab")).toBe("1\n2\n");
    expect(there("xaa")).toBe(false);
  });

  it("CWE-59: does not write through a link planted as an output", () => {
    write("in", "1\n");
    link(at("outside/secret"), "xaa");
    expect(() => split(at("in"), at("x"))).toThrow(/regular file/);
    untouched();
  });

  it("CWE-367: nor one planted after the check", () => {
    write("in", "1\n");
    const racing = faulty(once("openWrite", "xaa", () => link(at("outside/secret"), "xaa")));
    expect(() => split(at("in"), at("x"), racing)).toThrow(/xaa/);
    untouched();
  });
});
