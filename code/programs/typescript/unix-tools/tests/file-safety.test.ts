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
import { openInput, parseCount, planSplit, splitStream, type SplitMode } from "../src/split.js";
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
        if (key === "openWrite" && chownError) {
          return { ...result, file: { ...result.file, chown: () => { throw chownError(); } } };
        }
        if (key !== "pin") return result;
        const chown = chownError ? () => { throw chownError(); } : result.chown;
        return { ...result, chown, openDir: () => wrap(result.openDir()) };
      };
    }
    inner.set(out as unknown as Dir, dir);
    return out as unknown as Dir;
  };
  return { euid: real.euid, openDir: (p) => wrap(real.openDir(p)) };
}

/** A hook that runs `act` once, at the first matching call. */
function once(method: keyof Dir, name: string | undefined, act: () => void): Hook {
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
    // `mv -n` moves a non-directory with link(2), which fails the same way.
    if ((method !== "rename" && method !== "link") || failed) return;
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
    expect(() => planSplit({}, { ...suffix, additionalSuffix: "/../e" })).toThrow(/separator/);
    expect(() => planSplit({}, { ...suffix, suffixLength: 0 })).toThrow(/suffix length/);
    expect(() => planSplit({}, { ...suffix, suffixLength: 33 })).toThrow(/at most 32/);
    expect(planSplit({}, { ...suffix, suffixLength: 32 })).toEqual({ by: "lines", count: 1000 });
    expect(() => planSplit({ lines: 0 }, suffix)).toThrow(/number of lines/);
    expect(() => planSplit({ bytes: "0K" }, suffix)).toThrow(/number of bytes/);
    expect(() => planSplit({ number: "-2" }, suffix)).toThrow(/number of chunks/);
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
    return { safeFs: { euid: real.euid, openDir: (p) => record(real.openDir(p)) }, chowned };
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
  const byLine: SplitMode = { by: "lines", count: 1 };
  const split = (input: string, prefix: string, safeFs: SafeFs = real, mode: SplitMode = byLine) => {
    const source = openInput(safeFs, input);
    try {
      splitStream(safeFs, source, mode, prefix, suffix, 0o022);
    } finally {
      source.close();
    }
  };

  it("writes the chunks", () => {
    write("in", "1\n2\n");
    split(at("in"), at("x"));
    expect([read("xaa"), read("xab"), mode("xaa")]).toEqual(["1\n", "2\n", 0o644]);
  });

  it("keeps bytes that are not UTF-8, and invents no newline", () => {
    const data = Buffer.from([0xff, 0x0a, 0xfe]);
    fs.writeFileSync(at("in"), data);
    split(at("in"), at("x"));
    expect(Buffer.concat([fs.readFileSync(at("xaa")), fs.readFileSync(at("xab"))])).toEqual(data);
  });

  it("streams an input larger than its buffer, by lines, bytes and pieces", () => {
    const data = Buffer.from("0123456789\n".repeat(20_000));
    fs.writeFileSync(at("big"), data);
    const joined = (prefix: string) =>
      Buffer.concat(
        fs.readdirSync(tmp).filter((n) => n.startsWith(prefix)).sort().map((n) => fs.readFileSync(at(n))),
      );
    for (const [prefix, mode, pieces] of [
      ["l-", { by: "lines", count: 7000 }, 3],
      ["b-", { by: "bytes", count: 100_000 }, 3],
      ["n-", { by: "number", count: 3 }, 3],
    ] as const) {
      split(at("big"), at(prefix), real, mode);
      expect(fs.readdirSync(tmp).filter((n) => n.startsWith(prefix))).toHaveLength(pieces);
      expect(joined(prefix).equals(data)).toBe(true);
    }
    expect(read("l-aa").split("\n")).toHaveLength(7001);
  });

  it("CWE-73: never overwrites its input", () => {
    write("xab", "1\n2\n");
    expect(() => split(at("xab"), at("x"))).toThrow(/overwrite input/);
    expect(read("xab")).toBe("1\n2\n");
    // Pieces before the refusal stay, as with GNU.
    expect(read("xaa")).toBe("1\n");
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

// ---------------------------------------------------------------------------
// Findings of the security review.
// ---------------------------------------------------------------------------

describe.runIf(linux)("F2: the mv staging directory", () => {
  const stage = ".mv-staging-0";
  /** Run `mv moved dest` across devices, tampering just before the re-open. */
  const tampered = (tamper: () => void, euid?: number) => {
    mkdir("moved");
    write("moved/a", "a");
    const safeFs = faulty(crossDevice(once("openDir", stage, tamper)));
    return () => moveFile(euid === undefined ? safeFs : { ...safeFs, euid }, at("moved"), at("dest"), mv());
  };
  const intact = () => {
    expect(read("moved/a")).toBe("a");
    expect(there("dest")).toBe(false);
  };

  it("CWE-377: aborts if the directory has another mode", () => {
    expect(tampered(() => fs.chmodSync(at(stage), 0o755))).toThrow(/tampered/);
    intact();
    expect(there(stage)).toBe(false); // empty and still the one held: tidied
  });

  it("CWE-367: aborts if the directory is not empty", () => {
    expect(tampered(() => write(`${stage}/planted`, "x"))).toThrow(/tampered/);
    intact();
    expect(read(`${stage}/planted`)).toBe("x");
  });

  it("CWE-377: aborts if someone else owns it", () => {
    expect(tampered(() => {}, real.euid + 1)).toThrow(/tampered/);
    intact();
    expect(there(stage)).toBe(false);
  });

  it("leaves a name that no longer leads to the directory held", () => {
    mkdir("moved");
    const racing = faulty(crossDevice(once("list", undefined, () => {
      fs.renameSync(at(stage), at("held"));
      mkdir(stage);
    })));
    expect(() => moveFile({ ...racing, euid: real.euid + 1 }, at("moved"), at("dest"), mv())).toThrow(/tampered/);
    expect([there(stage), there("held"), there("moved")]).toEqual([true, true, true]);
  });

  it("CWE-377: creates staged files exclusively", () => {
    mkdir("moved");
    write("moved/a", "mine");
    const racing = faulty(crossDevice(once("openWrite", "a", () => write(`${stage}/dest/a`, "planted"))));
    expect(() => moveFile(racing, at("moved"), at("dest"), mv())).toThrow(/exists/);
    expect(read("moved/a")).toBe("mine");
  });

  it("negative control: the same tampering goes unseen by a plain re-open", () => {
    mkdir(stage);
    fs.chmodSync(at(stage), 0o755);
    write(`${stage}/planted`, "x");
    expect(() => real.openDir(at(stage)).close()).not.toThrow();
  });
});

describe.runIf(linux)("F3: names and link targets are bytes", () => {
  const raw = Buffer.from([0x61, 0xff]); // "a" then a byte that is not UTF-8
  const rawAt = (dir: string) => Buffer.concat([Buffer.from(`${at(dir)}/`), raw]);

  it("copies a link target byte for byte, in cp and across devices", () => {
    mkdir("src");
    fs.symlinkSync(raw, at("src/l"));
    copyFile(real, at("src"), at("copy"), cp({ recursive: true }));
    expect(fs.readlinkSync(at("copy/l"), "buffer")).toEqual(raw);
    moveFile(faulty(crossDevice()), at("copy"), at("dest"), mv());
    expect(fs.readlinkSync(at("dest/l"), "buffer")).toEqual(raw);
  });

  it("negative control: decoding the target changes it", () => {
    fs.symlinkSync(raw, at("l"));
    expect(Buffer.from(fs.readlinkSync(at("l")))).not.toEqual(raw);
  });

  it("CWE-22: refuses a name it cannot reproduce instead of touching another", () => {
    mkdir("d");
    fs.writeFileSync(rawAt("d"), "raw");
    write("d/a\uFFFD", "namesake"); // what the raw name decodes to
    fs.chmodSync(at("d/a\uFFFD"), 0o644);
    const errors: Error[] = [];
    chmodRecursive(real, at("d"), "700", ch, (err) => errors.push(err as Error));
    expect(errors.map((e) => e.message)).toEqual(expect.arrayContaining([expect.stringMatching(/not UTF-8/)]));
    expect(errors).toHaveLength(2);
    expect(mode("d/a\uFFFD")).toBe(0o644);
    expect(() => chmodFile(real, at("d/a\uFFFD"), "700", ch)).toThrow(/not UTF-8/);
    expect(() => real.openDir(at("a\uFFFD"))).toThrow(/not UTF-8/);
  });

  it("negative control: the decoded name is a different file", () => {
    mkdir("d");
    fs.writeFileSync(rawAt("d"), "raw");
    write("d/a\uFFFD", "namesake");
    const decoded = fs.readdirSync(at("d")).map((name) => read(`d/${name}`));
    expect(decoded).toEqual(["namesake", "namesake"]);
  });
});

describe.runIf(linux)("F4: cross-device mv -n", () => {
  const moveNoClobber = (safeFs: SafeFs) => () => moveFile(safeFs, at("f"), at("dest"), mv({ noClobber: true }));

  it("CWE-367: keeps a file that appears just before publishing", () => {
    write("f", "mine");
    const racing = faulty(crossDevice(once("link", "dest", () => write("dest", "theirs"))));
    expect(moveNoClobber(racing)).toThrow(/exists/);
    expect([read("f"), read("dest")]).toEqual(["mine", "theirs"]);
    expect(fs.readdirSync(tmp).sort()).toEqual(["dest", "f", "outside"]);
  });

  it("publishes by link when nothing is there", () => {
    write("f", "mine");
    moveNoClobber(faulty(crossDevice()))();
    expect([there("f"), read("dest")]).toEqual([false, "mine"]);
    expect(fs.statSync(at("dest")).nlink).toBe(1);
  });

  it("refuses a directory that appears in the way", () => {
    mkdir("f");
    const racing = faulty(crossDevice(once("pin", "dest", () => mkdir("dest"))));
    expect(moveNoClobber(racing)).toThrow(/appeared/);
    expect(there("f")).toBe(true);
  });

  it("negative control: rename would have replaced it", () => {
    write("f", "mine");
    write("dest", "theirs");
    fs.renameSync(at("f"), at("dest"));
    expect(read("dest")).toBe("mine");
  });
});

describe.runIf(linux)("F5: cp sets permissions on what it filled", () => {
  const swap = () => {
    fs.renameSync(at("dest"), at("filled"));
    mkdir("dest");
    fs.chmodSync(at("dest"), 0o700);
  };

  it("CWE-367: a directory swapped after filling keeps its own mode", () => {
    mkdir("src");
    write("src/a", "a");
    fs.chmodSync(at("src"), 0o777);
    copyFile(faulty(once("openWrite", "a", swap)), at("src"), at("dest"), cp({ recursive: true, umask: 0 }));
    expect([mode("filled"), mode("dest")]).toEqual([0o777, 0o700]);
  });

  it("negative control: changing it by name hits the newcomer", () => {
    mkdir("dest");
    swap();
    fs.chmodSync(at("dest"), 0o777);
    expect(mode("dest")).toBe(0o777);
  });
});

describe.runIf(linux)("F6: an inherited set-group-ID bit", () => {
  it("is kept by cp -R", () => {
    mkdir("shared");
    fs.chmodSync(at("shared"), 0o2775);
    mkdir("src/sub");
    copyFile(real, at("src"), at("shared/copy"), cp({ recursive: true }));
    expect(mode("shared/copy") & 0o2000).toBe(0o2000);
    expect(mode("shared/copy/sub") & 0o2000).toBe(0o2000);
  });

  it("negative control: a plain chmod would drop it", () => {
    mkdir("shared");
    fs.chmodSync(at("shared"), 0o2775);
    mkdir("shared/d");
    expect(mode("shared/d") & 0o2000).toBe(0o2000);
    fs.chmodSync(at("shared/d"), 0o755);
    expect(mode("shared/d") & 0o2000).toBe(0);
  });
});

describe.runIf(linux)("F7: cp -n and -u against a late arrival", () => {
  const late = () => faulty(once("openWrite", "b", () => {
    write("b", "theirs");
    fs.utimesSync(at("b"), 2000, 2000);
  }));
  const copyOnto = (extra: Partial<CopyOptions>) => {
    write("a", "mine");
    fs.utimesSync(at("a"), 1000, 1000);
    copyFile(late(), at("a"), at("b"), cp(extra));
    return read("b");
  };

  it("CWE-367: -n keeps it", () => expect(copyOnto({ noClobber: true })).toBe("theirs"));
  it("CWE-367: -u keeps a newer one", () => expect(copyOnto({ update: true })).toBe("theirs"));
  it("negative control: without them it is replaced", () => expect(copyOnto({})).toBe("mine"));
});

describe.runIf(linux)("F8 and F10: what the adapter asks of the host", () => {
  const { O_CREAT, O_EXCL } = fs.constants;

  it("CWE-59: opens an existing file with O_CREAT, so protected_regular applies", () => {
    write("f", "f");
    const flags: number[] = [];
    const recorded = createNodeFs("linux", {
      openSync: (file, f, m) => {
        if (file.endsWith("/f")) flags.push(f);
        return fs.openSync(file, f, m);
      },
    });
    const dir = recorded.openDir(tmp);
    const opened = dir.openWrite("f");
    opened.file.close();
    expect(opened.created).toBe(false);
    expect(flags.map((f) => [(f & O_CREAT) !== 0, (f & O_EXCL) !== 0])).toEqual([
      [true, true],
      [true, false],
    ]);
    expect(() => dir.openWrite("f", true)).toThrow(/exists/);
    dir.close();
  });

  it("refuses a /proc that does not lead back to what is held", () => {
    const elsewhere = () => fs.statSync(tmp, { bigint: true });
    expect(() => createNodeFs("linux", { statSync: elsewhere })).toThrow(/\/proc\/self\/fd is not usable/);
    const missing = () => {
      throw new Error("ENOENT");
    };
    expect(() => createNodeFs("linux", { statSync: missing })).toThrow(/not usable/);
    expect(() => createNodeFs("linux")).not.toThrow(); // negative control
  });

  it("never shows a /proc path in an error", () => {
    write("f", "f");
    const dir = real.openDir(tmp);
    const file = dir.pin("f", false);
    const failures = [
      () => dir.mkdir("f", 0o700),
      () => dir.rmdir("f"),
      () => dir.openDir("f"),
      () => dir.readlink("f"),
      () => dir.symlink("x", "f"),
      () => dir.rename("none\nline", dir, "x"),
      () => file.openDir(),
    ];
    for (const fail of failures) {
      let message = "";
      try {
        fail();
      } catch (err) {
        message = (err as Error).message;
      }
      expect(message).toMatch(/^'/);
      expect(message).not.toContain("/proc");
    }
    file.close();
    dir.close();
  });
});

describe.runIf(linux)("N2: a directory cp has just made", () => {
  const recursive = cp({ recursive: true });
  /** Run `cp -R src dest`, tampering between `mkdir` and taking hold. */
  const tampered = (tamper: () => void, euid: number = real.euid) => {
    mkdir("src");
    write("src/a", "a");
    const safeFs = faulty(once("pin", "dest", tamper));
    return () => copyFile({ ...safeFs, euid }, at("src"), at("dest"), recursive);
  };
  const swapFor = (mode: number) => () => {
    fs.rmdirSync(at("dest"));
    mkdir("dest");
    fs.chmodSync(at("dest"), mode);
  };

  it("CWE-367: is refused if others can get into it", () => {
    expect(tampered(swapFor(0o770))).toThrow(/tampered/);
    expect(fs.readdirSync(at("dest"))).toEqual([]);
    expect(mode("dest")).toBe(0o770);
  });

  it("CWE-367: is refused if something is already in it", () => {
    expect(tampered(() => write("dest/planted", "x"))).toThrow(/tampered/);
    expect(fs.readdirSync(at("dest"))).toEqual(["planted"]);
  });

  it("CWE-367: is refused if someone else owns it", () => {
    expect(tampered(() => {}, real.euid + 1)).toThrow(/tampered/);
    expect(fs.readdirSync(at("dest"))).toEqual([]);
  });

  it("negative control: untouched, it is filled and given its mode", () => {
    tampered(() => {})();
    expect([read("dest/a"), mode("dest")]).toEqual(["a", 0o755]);
  });

  it("is still merged into when it already exists and is shared", () => {
    mkdir("src");
    write("src/a", "a");
    mkdir("dest/src");
    fs.chmodSync(at("dest/src"), 0o777);
    copyFile(real, at("src"), at("dest"), recursive);
    expect([read("dest/src/a"), mode("dest/src")]).toEqual(["a", 0o777]);
  });
});

describe.runIf(linux)("split pieces and sizes", () => {
  const suffix = { suffixLength: 2, numeric: false, hex: false, additionalSuffix: "" };
  const source = (chunks: Array<() => number>, size: number | null) => ({
    info: { dev: 0n, ino: 0n },
    size,
    read: (buffer: Uint8Array) => {
      const next = chunks.shift();
      if (next === undefined) return 0;
      const n = next();
      buffer.fill(0x61, 0, n);
      return n;
    },
    close: () => {},
  });

  it("CWE-377: a new piece is private until it is complete", () => {
    const seen: number[] = [];
    const chunks = [() => 1, () => (seen.push(mode("p-aa")), 1)];
    splitStream(real, source(chunks, null), { by: "bytes", count: 4 }, at("p-"), suffix, 0o022);
    expect([seen, mode("p-aa")]).toEqual([[0o600], 0o644]);
  });

  it("CWE-377: and stays private if it is never completed", () => {
    const failing = [() => 1, () => {
      throw new Error("read failed");
    }];
    expect(() => splitStream(real, source(failing, null), { by: "bytes", count: 4 }, at("p-"), suffix, 0)).toThrow(
      "read failed",
    );
    expect(mode("p-aa")).toBe(0o600);
  });

  it("leaves an existing piece's mode alone", () => {
    write("p-aa", "old");
    fs.chmodSync(at("p-aa"), 0o640);
    splitStream(real, source([() => 1], null), { by: "bytes", count: 4 }, at("p-"), suffix, 0);
    expect([read("p-aa"), mode("p-aa")]).toEqual(["a", 0o640]);
  });

  it("-n refuses a size of zero that is not true, and writes nothing", () => {
    const lying = source([() => 3], 0);
    expect(() => splitStream(real, lying, { by: "number", count: 3 }, at("p-"), suffix, 0)).toThrow(/size/);
    splitStream(real, source([], 0), { by: "number", count: 3 }, at("p-"), suffix, 0);
    expect(fs.readdirSync(tmp)).toEqual(["outside"]);
  });

  it("-n refuses a /proc file", () => {
    const input = openInput(real, "/proc/version");
    expect(() => splitStream(real, input, { by: "number", count: 3 }, at("p-"), suffix, 0)).toThrow(/size/);
    input.close();
    expect(fs.readdirSync(tmp)).toEqual(["outside"]);
  });
});

describe.runIf(linux)("R1: the name of a new directory now leads to a file", () => {
  it("CWE-367/732: cp -R refuses before changing that file's mode", () => {
    mkdir("src");
    write("src/a", "a");
    // Between mkdir and taking hold, swap in a file of ours that is private
    // already, so that only its kind gives it away.
    const swapped = faulty(once("pin", "dest", () => {
      fs.rmdirSync(at("dest"));
      write("dest", "mine");
      fs.chmodSync(at("dest"), 0o600);
    }));
    expect(() => copyFile(swapped, at("src"), at("dest"), cp({ recursive: true }))).toThrow(/tampered/);
    expect([mode("dest"), read("dest")]).toEqual([0o600, "mine"]);
  });
});

describe.runIf(linux)("a restrictive umask on a directory cp has just made", () => {
  /**
   * The real filesystem, except that the new directory behaves as one made
   * under `umask 0500`: it cannot be listed or searched until it is chmodded.
   * Asking the kernel would not work as root, which may do both anyway.
   */
  const underUmask = (): SafeFs => {
    let unlocked = false;
    const denied = () => {
      if (!unlocked) throw Object.assign(new Error("permission denied"), { code: "EACCES" });
    };
    const wrap = (dir: Dir, fresh: boolean): Dir => ({
      ...dir,
      list: () => {
        if (fresh) denied();
        return dir.list();
      },
      pin: (name, follow) => {
        const pinned = dir.pin(name, follow);
        const made = name === "dest";
        return {
          ...pinned,
          chmod: (bits) => {
            if (made) unlocked = true;
            pinned.chmod(bits);
          },
          openDir: () => {
            if (made) denied();
            return wrap(pinned.openDir(), made);
          },
        };
      },
    });
    return { euid: real.euid, openDir: (p) => wrap(real.openDir(p), false) };
  };

  it("does not stop cp -R", () => {
    mkdir("src");
    write("src/a", "a");
    copyFile(underUmask(), at("src"), at("dest"), cp({ recursive: true }));
    expect(read("dest/a")).toBe("a");
  });
});
