/**
 * physical-dotdot.test.ts -- `..` after a symbolic link means what the kernel
 * says it means (#24031).
 *
 *     dir/
 *       deep/sub/          l    -> deep/sub
 *       deep/f             kernel:  l/..  is  deep
 *       f                  textual: l/..  is  dir
 *
 * The two answers differ, and each tool here is asked for the kernel's.
 * Expected values come from the kernel itself (`fs.realpathSync.native`).
 */

import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import type { ToolHost } from "../src/tool-io.js";
import { run as realpath } from "../src/realpath.js";
import { createArchive, extractArchive, listArchive, run as tar } from "../src/tar.js";
import { run as ln } from "../src/ln.js";
import { run as diff } from "../src/diff.js";
import { run as du } from "../src/du.js";
import { run as ls } from "../src/ls.js";

const at = (name: string) => fileURLToPath(new URL(`../${name}`, import.meta.url));
const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;

const EXTRACT = {
  preservePermissions: false,
  keepOldFiles: false,
  stripComponents: 0,
  verbose: false,
  filterFiles: [],
};

let dir = "";
/** The kernel's answer for `name`, taken relative to the tree. */
const kernel = (name: string) => fs.realpathSync.native(`${dir}/${name}`);

beforeEach(() => {
  dir = fs.realpathSync.native(fs.mkdtempSync(path.join(os.tmpdir(), "dotdot-")));
  fs.mkdirSync(`${dir}/deep/sub`, { recursive: true });
  fs.symlinkSync("deep/sub", `${dir}/l`);
  fs.writeFileSync(`${dir}/deep/f`, "deep\n");
  fs.writeFileSync(`${dir}/f`, "textual\n");
  fs.writeFileSync(`${dir}/y.tar`, createArchive(["f"], `${dir}/deep`).buffer);
});

afterEach(() => {
  fs.rmSync(dir, { recursive: true, force: true });
});

/** Run a tool in-process, in the tree. */
function inTree(run: (host: ToolHost) => void, ...args: string[]) {
  const seen = { out: "", err: "", status: undefined as number | undefined };
  const host = {
    argv: ["node", "tool", ...args],
    platform: "linux",
    env: {},
    cwd: () => dir,
    stdout: { write: (t: string) => ((seen.out += t), true) },
    stderr: { write: (t: string) => (seen.err += t) },
    exit: (status = 0) => {
      seen.status = status;
      throw new Error("exit");
    },
  } as unknown as ToolHost;
  try {
    run(host);
  } catch (err) {
    if (seen.status === undefined) throw err;
  }
  return { out: seen.out, err: seen.err, status: seen.status ?? Number(host.exitCode ?? 0) };
}

describe.skipIf(process.platform === "win32")("the real CLI", () => {
  const real = (tool: string, ...words: string[]) =>
    spawnSync(process.execPath, ["--import", TSX, at(`src/${tool}.ts`), ...words], {
      cwd: dir,
      encoding: "utf-8",
      timeout: 30_000,
    });

  it("realpath l/.. prints the parent of the link's target", () => {
    const result = real("realpath", "l/..");
    expect([result.stdout, result.stderr, result.status]).toEqual([`${kernel("l/..")}\n`, "", 0]);
  }, 40_000);

  it("tar -x -C l/.. extracts where the kernel resolves it", () => {
    const result = real("tar", "-x", "-f", "y.tar", "-C", "l/..");
    expect([result.stderr, result.status]).toEqual(["", 0]);
    expect(fs.readFileSync(`${kernel("l/..")}/f`, "utf-8")).toBe("deep\n");
    expect(fs.readFileSync(`${dir}/f`, "utf-8")).toBe("textual\n");
  }, 40_000);
});

describe.skipIf(process.platform === "win32")("realpath", () => {
  it.each([[[]], [["-e"]], [["-m"]]])("%j follows the link before '..'", (flags) => {
    for (const name of ["l/..", "l/../f", `${"l/../"}sub/..`]) {
      expect(inTree(realpath, ...flags, name).out).toBe(`${kernel(name)}\n`);
      expect(inTree(realpath, ...flags, `${dir}/${name}`).out).toBe(`${kernel(name)}\n`);
    }
  });

  it("-s removes '..' from the text", () => {
    expect(inTree(realpath, "-s", "l/..").out).toBe(`${dir}\n`);
    expect(inTree(realpath, "-s", "l/../f").out).toBe(`${dir}/f\n`);
  });

  it.each([[[]], [["-e"]]])("%j refuses what the kernel refuses", (flags) => {
    for (const name of ["nope", "l/../nope", "nope/..", "f/..", "f/", "l/nope/.."]) {
      const result = inTree(realpath, ...flags, name);
      expect([name, result.out, result.status]).toEqual([name, "", 1]);
    }
  });

  it("applies to --relative-to and --relative-base", () => {
    expect(inTree(realpath, "--relative-to=l/..", "deep/f").out).toBe("f\n");
    expect(inTree(realpath, "--relative-base=l/..", "deep/f").out).toBe("f\n");
  });

  // What GNU `realpath -m` prints for each, relative to the tree.
  it.each<[string, string]>([
    ["l/../nope", "deep/nope"],
    ["l/nope/..", "deep/sub"],
    ["l/../nope/more", "deep/nope/more"],
    ["nope/../l/..", "deep"],
    ["nope/..", ""],
    ["f/..", ""],
    ["f/x", "f/x"],
    ["f/", "f"],
    ["dangling", "nowhere/x"],
    ["dangling/..", "nowhere"],
    ["absolute", "deep/gone"],
    ["l/../up/y", "y"],
    ["loop", "loop"],
    ["loop/x", "loop/x"],
  ])("-m %s is %j", (name, expected) => {
    fs.symlinkSync("nowhere/x", `${dir}/dangling`);
    fs.symlinkSync(`${dir}/l/../gone`, `${dir}/absolute`);
    fs.symlinkSync("../gone/..", `${dir}/deep/up`);
    fs.symlinkSync("loop", `${dir}/loop`);
    expect(inTree(realpath, "-m", name)).toEqual({
      out: `${expected ? `${dir}/${expected}` : dir}\n`,
      err: "",
      status: 0,
    });
  });

  it.skipIf(process.platform !== "linux")("-m refuses a dangling link to a name that is not UTF-8", () => {
    fs.symlinkSync(Buffer.from("caf\xe9", "latin1"), `${dir}/bad`);
    const result = inTree(realpath, "-m", "bad/x");
    expect([result.out, result.status]).toEqual(["", 1]);
    expect(result.err).toContain("\\u{FFFD}");
  });
});

describe.skipIf(process.platform === "win32")("tar", () => {
  it.each(["l/..", "l/../new", `l/../new/deeper`])("extracts into %s", (name) => {
    expect(inTree(tar, "-x", "-f", `${dir}/y.tar`, "-C", name).status).toBe(0);
    expect(fs.readFileSync(`${dir}/${name}/f`, "utf-8")).toBe("deep\n");
    expect(fs.readFileSync(`${dir}/f`, "utf-8")).toBe("textual\n");
  });

  it("extracts into an absolute, and a relative library, output directory", () => {
    extractArchive(fs.readFileSync(`${dir}/y.tar`), `${dir}/l/../a`, EXTRACT);
    expect(fs.existsSync(`${dir}/deep/a/f`)).toBe(true);
    const relative = `${path.relative(process.cwd(), dir)}/l/../b`;
    extractArchive(fs.readFileSync(`${dir}/y.tar`), relative, EXTRACT);
    expect(fs.existsSync(`${dir}/deep/b/f`)).toBe(true);
  });

  it.each([
    "dangling",
    "dangling/..",
    "loop/x",
    "f/x",
    "f/..",
    // The first name is missing, so these are walked one name at a time.
    "nope/../f/..",
    "nope/../f/.",
    "nope/../f/",
    "nope/../f/x",
    "nope/../loop/..",
    "nope/../dangling/..",
  ])("refuses -C %s", (name) => {
    fs.symlinkSync("nowhere/x", `${dir}/dangling`);
    fs.symlinkSync("loop", `${dir}/loop`);
    const before = fs.readdirSync(dir).sort();
    expect(inTree(tar, "-x", "-f", `${dir}/y.tar`, "-C", name).status).toBeGreaterThan(0);
    expect(fs.readdirSync(dir).sort()).toEqual(before);
    expect(fs.readFileSync(`${dir}/f`, "utf-8")).toBe("textual\n");
  });

  it.each<[string[], string[]]>([
    [["-C", "l/..", "f"], ["f"]],
    [["l/../f"], ["l/../f"]],
    [["-C", "l", "."], ["./", "./"]],
  ])("-c %j archives what the kernel finds", (words, names) => {
    expect(inTree(tar, "-c", "-f", `${dir}/c.tar`, ...words.map((w) => (w.startsWith("l/../") ? `${dir}/${w}` : w))).status).toBe(0);
    const entries = listArchive(fs.readFileSync(`${dir}/c.tar`));
    if (names[0] === "./") {
      expect(entries.map((e) => [e.name, e.typeflag])).toEqual([["./", "5"]]);
    } else {
      expect(entries.map((e) => e.size)).toEqual([5]);
    }
  });

  it("-c walks a directory named through '..'", () => {
    const { buffer, entries } = createArchive(["l/.."], dir);
    expect(entries).toEqual(["l/../", "l/../f", "l/../sub/"]);
    expect(listArchive(buffer).find((e) => e.name === "l/../f")?.size).toBe(5);
  });

  it("-c still archives a link named with a trailing slash as a link", () => {
    expect(listArchive(createArchive(["l/"], dir).buffer).map((e) => e.typeflag)).toEqual(["2"]);
  });
});

describe.skipIf(process.platform === "win32")("other tools that build a path under an operand", () => {
  it("ln puts the link where the kernel finds the directory", () => {
    expect(inTree(ln, "-s", `${dir}/f`, `${dir}/l/..`).err).toContain("ln:");
    expect(fs.readdirSync(dir).sort()).toEqual(["deep", "f", "l", "y.tar"]);
    fs.writeFileSync(`${dir}/target`, "");
    expect(inTree(ln, "-s", `${dir}/target`, `${dir}/l/..`).status).toBe(0);
    expect(fs.readlinkSync(`${kernel("l/..")}/target`)).toBe(`${dir}/target`);
    fs.writeFileSync(`${dir}/one`, "");
    fs.writeFileSync(`${dir}/two`, "");
    expect(inTree(ln, `${dir}/one`, `${dir}/two`, `${dir}/l/..`).status).toBe(0);
    expect(fs.readdirSync(kernel("l/..")).sort()).toEqual(["f", "one", "sub", "target", "two"]);
  });

  it("diff compares the files under the directory the kernel finds", () => {
    fs.mkdirSync(`${dir}/other`);
    fs.writeFileSync(`${dir}/other/f`, "deep\n");
    fs.mkdirSync(`${dir}/other/sub`);
    fs.writeFileSync(`${dir}/deep/y.tar`, "");
    fs.writeFileSync(`${dir}/other/y.tar`, "");
    expect(inTree(diff, "-r", `${dir}/l/..`, `${dir}/other`).out).toBe("");
  });

  it("du counts the directory the kernel finds", () => {
    fs.writeFileSync(`${dir}/deep/big`, Buffer.alloc(1_000_000));
    const size = (name: string) => inTree(du, "-s", `${dir}/${name}`).out.split("\t")[0];
    expect(size("l/..")).toBe(size("deep"));
    expect(Number(size("l/.."))).toBeGreaterThan(900);
  });

  it("ls -l describes the files in the directory the kernel finds", () => {
    expect(inTree(ls, "-l", `${dir}/l/..`).out).toMatch(/ 5 .* f\n/);
  });
});

// ---------------------------------------------------------------------------
// `ln -f` removes the destination first, so it must not be the source.
// ---------------------------------------------------------------------------

/** Words for `ln`, and the file that must still hold what it held. */
const SELF: Array<[string[], string]> = [
  [["-f", "deep/f", "l/.."], "deep/f"],
  [["-sf", "deep/f", "l/.."], "deep/f"],
  [["-f", "d2/g", "d2"], "d2/g"],
  [["-sf", "d2/g", "d2/."], "d2/g"],
];

/** The tree `ln` is run in: `dir` plus `d2/g`. */
function addD2(): void {
  fs.mkdirSync(`${dir}/d2`);
  fs.writeFileSync(`${dir}/d2/g`, "g\n");
}

/** `name` is still the same plain file, with the same content. */
function survives(name: string, run: () => void): void {
  const before = [fs.lstatSync(`${dir}/${name}`).ino, fs.readFileSync(`${dir}/${name}`, "utf-8")];
  run();
  expect(fs.lstatSync(`${dir}/${name}`).isFile()).toBe(true);
  expect([fs.lstatSync(`${dir}/${name}`).ino, fs.readFileSync(`${dir}/${name}`, "utf-8")]).toEqual(before);
}

describe.skipIf(process.platform === "win32")("ln -f never removes what it links from", () => {
  it.each(SELF)("the real CLI: ln %j", (words, file) => {
    addD2();
    survives(file, () => {
      const result = spawnSync(process.execPath, ["--import", TSX, at("src/ln.ts"), ...words], {
        cwd: dir,
        encoding: "utf-8",
        timeout: 30_000,
      });
      expect(result.stderr).toMatch(/^ln: '.*' and '.*' are the same file\n$/);
      expect(result.status).toBe(1);
    });
  }, 40_000);

  // In-process, so every operand is absolute but the text of a symbolic link.
  const absolute = (words: string[]) =>
    words.map((w) => (w.startsWith("-") ? w : `${dir}/${w}`));

  it.each(SELF)("in process: ln %j", (words, file) => {
    addD2();
    survives(file, () => {
      const result = inTree(ln, ...absolute(words));
      expect(result.err).toContain("are the same file");
      expect(result.status).toBe(1);
    });
  });

  it("-s reads the source from the destination's directory too", () => {
    addD2();
    fs.symlinkSync("g", `${dir}/d2/alias`);
    for (const source of ["g", "alias", "./g"]) {
      survives("d2/g", () => {
        expect(inTree(ln, "-sf", source, `${dir}/d2/g`).err).toContain("are the same file");
      });
    }
  });

  it("does not hard link a symbolic link over the file it leads to", () => {
    fs.symlinkSync(`${dir}/f`, `${dir}/sym`);
    survives("f", () => {
      expect(inTree(ln, "-f", `${dir}/sym`, `${dir}/f`).err).toContain("are the same file");
    });
  });

  it.each([
    ["nope", "failed to access"],
    ["deep", "hard link not allowed for directory"],
  ])("keeps the destination when %s cannot be hard linked", (source, message) => {
    survives("f", () => {
      const result = inTree(ln, "-f", `${dir}/${source}`, `${dir}/f`);
      expect(result.err).toContain(message);
      expect(result.status).toBe(1);
    });
  });

  it("still replaces another file, and a link that points at the source", () => {
    fs.symlinkSync(`${dir}/f`, `${dir}/sym`);
    expect(inTree(ln, "-f", `${dir}/f`, `${dir}/sym`).status).toBe(0);
    expect(fs.lstatSync(`${dir}/sym`).ino).toBe(fs.lstatSync(`${dir}/f`).ino);
    expect(inTree(ln, "-sf", `${dir}/f`, `${dir}/deep/f`).status).toBe(0);
    expect(fs.readlinkSync(`${dir}/deep/f`)).toBe(`${dir}/f`);
    expect(inTree(ln, "-sf", "nowhere", `${dir}/deep/f`).status).toBe(0);
    expect(fs.readlinkSync(`${dir}/deep/f`)).toBe("nowhere");
  });
});
