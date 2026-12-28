/**
 * ln-atomic.test.ts -- `ln -f` never loses the destination (#24034).
 *
 *     link under a temporary name --> rename over the destination
 *            |                              |
 *            +-- fails: nothing changed     +-- fails: remove the temporary
 *
 * Failures are injected through `LnOps`: the real calls, with one replaced.
 */

import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import type { ToolHost } from "../src/tool-io.js";
import { run, type LnOps } from "../src/ln.js";
import { nodeLnOps } from "../src/node-io.js";

const SCRIPT = fileURLToPath(new URL("../src/ln.ts", import.meta.url));
const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;

let dir = "";
const at = (name: string) => `${dir}/${name}`;
const names = () => fs.readdirSync(dir).sort();

beforeEach(() => {
  dir = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), "ln-atomic-")));
  fs.writeFileSync(at("src"), "new\n");
  fs.writeFileSync(at("dest"), "old\n");
});

afterEach(() => {
  fs.rmSync(dir, { recursive: true, force: true });
});

/** `ln` in this process, on the real files but for what `changed` replaces. */
function ln(args: string[], changed: Partial<LnOps> = {}) {
  const seen = { out: "", err: "" };
  const host = {
    argv: ["node", "ln", ...args],
    stdout: { write: (t: string) => ((seen.out += t), true) },
    stderr: { write: (t: string) => (seen.err += t) },
    exit: () => {
      throw new Error("exit");
    },
  } as unknown as ToolHost;
  run(host, { ...nodeLnOps, ...changed });
  return { ...seen, status: Number(host.exitCode ?? 0) };
}

/** A host call that fails as the kernel would. */
const fails = (code: string) => (): never => {
  throw Object.assign(new Error(`${code}: injected`), { code });
};

/** `dest` is still the plain file it was. */
function untouched(run: () => void): void {
  const inode = fs.lstatSync(at("dest")).ino;
  run();
  expect(fs.lstatSync(at("dest")).ino).toBe(inode);
  expect(fs.readFileSync(at("dest"), "utf-8")).toBe("old\n");
  expect(names()).toEqual(["dest", "src"]);
}

describe.skipIf(process.platform === "win32")("ln -f replaces atomically", () => {
  it.each<[string[], Partial<LnOps>, string]>([
    [["-f"], { linkSync: fails("EXDEV") }, "EXDEV"],
    [["-f"], { renameSync: fails("EACCES") }, "EACCES"],
    [["-sf"], { symlinkSync: fails("ENOSPC") }, "ENOSPC"],
    [["-sf"], { renameSync: fails("EPERM") }, "EPERM"],
  ])("%j keeps the destination when the host says no (%#)", (flags, changed, code) => {
    untouched(() => {
      const result = ln([...flags, at("src"), at("dest")], changed);
      expect(result.err).toBe(`ln: cannot replace '${at("dest")}': ${code}: injected\n`);
      expect(result.status).toBe(1);
    });
  });

  it.each([["-f"], ["-sf"]])("%s never unlinks the destination", (flag) => {
    const removed: string[] = [];
    const result = ln([flag, "-v", at("src"), at("dest")], {
      unlinkSync: (file) => {
        removed.push(file);
        nodeLnOps.unlinkSync(file);
      },
      randomName: () => "tmp",
    });
    // The one unlink is of the temporary name, already renamed away.
    expect([result.err, result.status, removed]).toEqual(["", 0, [at(".dest.ln-tmp")]]);
    expect(result.out).toContain(at("dest"));
    expect(fs.readFileSync(at("dest"), "utf-8")).toBe("new\n");
    expect(names()).toEqual(["dest", "src"]);
  });

  it.each([["-f"], ["-sf"]])("%s tries another temporary name, never following a taken one", (flag) => {
    fs.writeFileSync(at("victim"), "victim\n");
    fs.symlinkSync("victim", at(".dest.ln-taken"));
    const offered = ["taken", "free"];
    const result = ln([flag, at("src"), at("dest")], { randomName: () => offered.shift() ?? "" });
    expect([result.err, result.status, offered]).toEqual(["", 0, []]);
    expect(fs.readFileSync(at("victim"), "utf-8")).toBe("victim\n");
    expect(fs.readlinkSync(at(".dest.ln-taken"))).toBe("victim");
    expect(fs.readFileSync(at("dest"), "utf-8")).toBe("new\n");
  });

  it("gives up when every temporary name is taken", () => {
    let tries = 0;
    untouched(() => {
      const result = ln(["-sf", at("src"), at("dest")], {
        symlinkSync: () => (tries++, fails("EEXIST")()),
        unlinkSync: fails("never"),
      });
      expect(result.err).toContain("EEXIST");
      expect(result.status).toBe(1);
    });
    expect(tries).toBe(100);
  });

  it("names the temporary file it could not remove", () => {
    const result = ln(["-sf", at("src"), at("dest")], {
      renameSync: fails("EPERM"),
      unlinkSync: fails("EACCES"),
      randomName: () => "left",
    });
    expect(result.err).toBe(
      `ln: could not remove temporary '${at(".dest.ln-left")}'\n` +
        `ln: cannot replace '${at("dest")}': EPERM: injected\n`
    );
    expect(result.status).toBe(1);
  });

  // rename(2) does nothing, and succeeds, when both names are one inode: what
  // a concurrent `ln -f src dest` leaves between our check and our rename.
  it.each([["-f"], ["-sf"]])("%s removes a temporary that the rename left", (flag) => {
    const result = ln([flag, at("src"), at("dest")], { renameSync: () => {} });
    expect([result.err, result.status]).toEqual(["", 0]);
    expect(names()).toEqual(["dest", "src"]);
    expect(fs.readFileSync(at("dest"), "utf-8")).toBe("old\n");
  });

  it("fails if a temporary is left after the rename and cannot be removed", () => {
    const result = ln(["-f", at("src"), at("dest")], {
      renameSync: () => {},
      unlinkSync: fails("EACCES"),
      randomName: () => "left",
    });
    expect(result.err).toBe(`ln: could not remove temporary '${at(".dest.ln-left")}'\n`);
    expect(result.status).toBe(1);
  });

  it("replaces a file whose name is as long as a name may be", () => {
    const long = at("x".repeat(255));
    fs.writeFileSync(long, "old\n");
    expect(ln(["-f", at("src"), long]).err).toBe("");
    expect(fs.readFileSync(long, "utf-8")).toBe("new\n");
  });
});

// ---------------------------------------------------------------------------
// `-n`: a link to a directory, given as the destination, is what is replaced.
// ---------------------------------------------------------------------------

/** `cur -> v1`, beside the directory `v2`. */
function versions(): void {
  fs.mkdirSync(at("v1"));
  fs.mkdirSync(at("v2"));
  fs.symlinkSync("v1", at("cur"));
}

describe.skipIf(process.platform === "win32")("ln -n with two operands", () => {
  it("-sfn retargets the link, and puts nothing in the old directory", () => {
    versions();
    expect(ln(["-sfn", "v2", at("cur")])).toMatchObject({ err: "", status: 0 });
    expect(fs.readlinkSync(at("cur"))).toBe("v2");
    expect(fs.readdirSync(at("v1"))).toEqual([]);
  });

  it("-sn without -f refuses to replace it", () => {
    versions();
    expect(ln(["-sn", "v2", at("cur")]).status).toBe(1);
    expect(fs.readlinkSync(at("cur"))).toBe("v1");
    expect(fs.readdirSync(at("v1"))).toEqual([]);
  });

  it("without -n the link still goes into the directory", () => {
    versions();
    expect(ln(["-sf", "v2", at("cur")]).status).toBe(0);
    expect(fs.readlinkSync(at("v1/v2"))).toBe("v2");
  });

  it("-n still puts the link into a real directory", () => {
    versions();
    expect(ln(["-sfn", "src", at("v1")]).status).toBe(0);
    expect(fs.readlinkSync(at("v1/src"))).toBe("src");
  });
});

describe.skipIf(process.platform === "win32")("ln -n with several operands", () => {
  it("refuses a link to a directory as the target directory", () => {
    versions();
    const result = () => ln(["-sfn", at("src"), at("dest"), at("cur")]);
    expect(result).toThrow("exit");
    expect(fs.readdirSync(at("v1"))).toEqual([]);
  });
});

// ---------------------------------------------------------------------------
// A directory operand is entered once (#24039). `d/NAME` is then the link's
// name, whatever is there. Expected behaviour is GNU 9.4's.
// ---------------------------------------------------------------------------

/** `d/x`: a directory, or a link to the directory `other`. */
function entry(kind: "directory" | "link"): void {
  fs.mkdirSync(at("d"));
  fs.mkdirSync(at("other"));
  if (kind === "directory") fs.mkdirSync(at("d/x"));
  else fs.symlinkSync("../other", at("d/x"));
  fs.writeFileSync(at("x"), "x\n");
}

describe.skipIf(process.platform === "win32")("ln enters a directory operand only once", () => {
  it.each([["-f"], ["-sf"], ["-sfn"]])("%s does not overwrite the directory d/x", (flags) => {
    entry("directory");
    const result = ln([flags, at("x"), at("d")]);
    expect(result.err).toBe(`ln: ${at("d/x")}: cannot overwrite directory\n`);
    expect(result.status).toBe(1);
    expect(fs.readdirSync(at("d/x"))).toEqual([]);
    expect(fs.readdirSync(at("d"))).toEqual(["x"]);
  });

  it.each([["-s"], ["-sn"], ["-v"]])("%s without -f finds d/x taken", (flags) => {
    entry("directory");
    const result = ln([flags, at("x"), at("d")]);
    expect([result.err.includes("EEXIST"), result.status]).toEqual([true, 1]);
    expect(fs.readdirSync(at("d/x"))).toEqual([]);
  });

  it.each([["-sf"], ["-sfn"]])("%s replaces the link d/x, not what is beyond it", (flags) => {
    entry("link");
    expect(ln([flags, at("x"), at("d")])).toMatchObject({ err: "", status: 0 });
    expect(fs.readlinkSync(at("d/x"))).toBe(at("x"));
    expect(fs.readdirSync(at("other"))).toEqual([]);
  });

  it("-f replaces the link d/x with a hard link", () => {
    entry("link");
    expect(ln(["-f", at("x"), at("d")])).toMatchObject({ err: "", status: 0 });
    expect(fs.lstatSync(at("d/x")).ino).toBe(fs.lstatSync(at("x")).ino);
    expect(fs.readdirSync(at("other"))).toEqual([]);
  });

  // GNU would make `d/x -> x`, a loop. The same-file check (#24031) refuses.
  it("-sf refuses to turn the link d/x into a link to itself", () => {
    entry("link");
    const result = ln(["-sf", "x", at("d")]);
    expect([result.err, result.status]).toEqual([`ln: 'x' and '${at("d/x")}' are the same file\n`, 1]);
    expect(fs.readlinkSync(at("d/x"))).toBe("../other");
    expect(fs.readdirSync(at("other"))).toEqual([]);
  });

  it("-s without -f leaves the link d/x, and puts nothing beyond it", () => {
    entry("link");
    expect(ln(["-s", at("x"), at("d")]).status).toBe(1);
    expect(fs.readlinkSync(at("d/x"))).toBe("../other");
    expect(fs.readdirSync(at("other"))).toEqual([]);
  });

  it("goes on to the other operands after a refusal", () => {
    entry("directory");
    const result = ln(["-sf", at("x"), at("src"), at("d")]);
    expect(result.status).toBe(1);
    expect(fs.readdirSync(at("d")).sort()).toEqual(["src", "x"]);
    expect(fs.readdirSync(at("d/x"))).toEqual([]);
  });

  it("looks at the destination without making any link", () => {
    entry("directory");
    const made: string[] = [];
    const record = (_: string, name: string) => void made.push(name);
    expect(ln(["-sf", at("x"), at("d")], { symlinkSync: record, linkSync: record }).status).toBe(1);
    expect(made).toEqual([]);
  });
});

describe.skipIf(process.platform === "win32")("the real CLI", () => {
  const real = (...words: string[]) =>
    spawnSync(process.execPath, ["--import", TSX, SCRIPT, ...words], {
      cwd: dir,
      encoding: "utf-8",
      timeout: 30_000,
    });

  it("ln -sfn v2 cur retargets cur", () => {
    versions();
    const result = real("-sfn", "v2", "cur");
    expect([result.stderr, result.status]).toEqual(["", 0]);
    expect(fs.readlinkSync(at("cur"))).toBe("v2");
    expect(fs.readdirSync(at("v1"))).toEqual([]);
    expect(names()).toEqual(["cur", "dest", "src", "v1", "v2"]);
  }, 40_000);

  it("ln -sfn a b cur fails, and writes nothing into cur's target", () => {
    versions();
    const result = real("-sfn", "src", "dest", "cur");
    expect([result.stderr, result.status]).toEqual(["ln: target 'cur' is not a directory\n", 1]);
    expect(fs.readlinkSync(at("cur"))).toBe("v1");
    expect(fs.readdirSync(at("v1"))).toEqual([]);
  }, 40_000);

  it("ln -sf x d refuses to go into the directory d/x", () => {
    entry("directory");
    const result = real("-sf", "x", "d");
    expect([result.stderr, result.status]).toEqual(["ln: d/x: cannot overwrite directory\n", 1]);
    expect(fs.readdirSync(at("d/x"))).toEqual([]);
  }, 40_000);

  it("ln -sf ../x d replaces the link d/x", () => {
    entry("link");
    const result = real("-sf", "../x", "d");
    expect([result.stderr, result.status]).toEqual(["", 0]);
    expect(fs.readlinkSync(at("d/x"))).toBe("../x");
    expect(fs.readdirSync(at("other"))).toEqual([]);
  }, 40_000);

  it("ln -sf sub/x refuses to go into the directory x", () => {
    fs.mkdirSync(at("sub"));
    fs.writeFileSync(at("sub/x"), "x\n");
    fs.mkdirSync(at("x"));
    const result = real("-sf", "sub/x");
    expect([result.stderr, result.status]).toEqual(["ln: x: cannot overwrite directory\n", 1]);
    expect(fs.readdirSync(at("x"))).toEqual([]);
  }, 40_000);

  it("ln -f src dest replaces an ordinary file", () => {
    const result = real("-f", "src", "dest");
    expect([result.stderr, result.status]).toEqual(["", 0]);
    expect(fs.lstatSync(at("dest")).ino).toBe(fs.lstatSync(at("src")).ino);
    expect(names()).toEqual(["dest", "src"]);
  }, 40_000);
});
