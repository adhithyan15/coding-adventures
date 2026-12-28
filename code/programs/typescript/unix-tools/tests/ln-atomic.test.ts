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

  it("ln -f src dest replaces an ordinary file", () => {
    const result = real("-f", "src", "dest");
    expect([result.stderr, result.status]).toEqual(["", 0]);
    expect(fs.lstatSync(at("dest")).ino).toBe(fs.lstatSync(at("src")).ino);
    expect(names()).toEqual(["dest", "src"]);
  }, 40_000);
});
