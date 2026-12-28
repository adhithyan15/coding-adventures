/**
 * tar-header.test.ts -- a header is believed only if its checksum holds and
 * every number in it reads exactly (#24047).
 *
 * A wrong `size` moves every header after it, so a reader can show or extract
 * members that are not there and miss ones that are. The expected listings
 * here are GNU tar's.
 */

import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import { createRequire } from "node:module";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { createArchive, createHeaderBlock, extractArchive, listArchive, parseHeaderBlock } from "../src/tar.js";
import { checksummed } from "./fixtures/tar-checksum.js";
import { archive } from "./fixtures/tar-numbers.js";

let dir = "";
beforeEach(() => {
  dir = fs.mkdtempSync(path.join(os.tmpdir(), "tar-header-"));
  fs.mkdirSync(`${dir}/out`);
});
afterEach(() => {
  fs.rmSync(dir, { recursive: true, force: true });
});

// ---------------------------------------------------------------------------
// Building archives.
// ---------------------------------------------------------------------------

/** The numeric fields: where each starts and how long it is. */
const FIELDS = { mode: [100, 8], uid: [108, 8], gid: [116, 8], size: [124, 12], mtime: [136, 12] } as const;
type Field = keyof typeof FIELDS;

/** `value` in base-256: a marker bit, then big-endian two's complement. */
function base256(value: bigint, length: number): Buffer {
  const bits = BigInt.asUintN(8 * length - 1, value) | (1n << BigInt(8 * length - 1));
  return Buffer.from(bits.toString(16).padStart(2 * length, "0"), "hex");
}

/** A header, with `fields` written over it byte for byte, then its checksum. */
function header(
  name: string,
  { size = 0, type = "0", fields = {} as Partial<Record<Field, Buffer | string>> } = {},
): Buffer {
  const block = createHeaderBlock({
    name, mode: 0o644, uid: 0, gid: 0, size, mtime: 0, typeflag: type, linkname: "",
  });
  for (const [field, bytes] of Object.entries(fields)) {
    const [at, length] = FIELDS[field as Field];
    block.fill(0, at, at + length);
    Buffer.from(bytes as string, "latin1").copy(block, at, 0, length);
  }
  return checksummed(block);
}

/** `text` padded to whole blocks. */
function data(text: string): Buffer {
  const blocks = Buffer.alloc(Math.ceil(text.length / 512) * 512);
  blocks.write(text, "latin1");
  return blocks;
}

const END = Buffer.alloc(1024);
const tarOf = (...blocks: Buffer[]) => Buffer.concat([...blocks, END]);

/** A good member, then one whose first name byte was changed afterwards. */
function flipped(): Buffer {
  const bad = header("flipped");
  bad[0] ^= 1;
  return tarOf(header("first"), bad);
}

const OPTIONS = {
  preservePermissions: false, keepOldFiles: false, stripComponents: 0, verbose: false, filterFiles: [],
};
const listed = (bytes: Buffer) => listArchive(bytes).filter((e) => e.problem === undefined).map((e) => e.name);
const problems = (bytes: Buffer) => listArchive(bytes).flatMap((e) => e.problem ?? []);

/** `-x` refuses, naming the trouble, and writes nothing. */
function refused(bytes: Buffer, message: RegExp) {
  expect(() => extractArchive(bytes, `${dir}/out`, OPTIONS)).toThrow(message);
  expect(fs.readdirSync(`${dir}/out`)).toEqual([]);
}

// ---------------------------------------------------------------------------
// The real program. One start each.
// ---------------------------------------------------------------------------

const TSX = pathToFileURL(createRequire(import.meta.url).resolve("tsx")).href;
const TAR = fileURLToPath(new URL("../src/tar.ts", import.meta.url));

const tar = (bytes: Buffer, ...args: string[]) => {
  fs.writeFileSync(`${dir}/in.tar`, bytes);
  return spawnSync(process.execPath, ["--import", TSX, TAR, ...args, "-f", "in.tar"], {
    cwd: dir,
    encoding: "utf-8",
    timeout: 30_000,
  });
};

describe("the real CLI", () => {
  it("-x writes nothing when a later checksum is wrong", () => {
    const result = tar(flipped(), "-x", "-C", "out");
    expect(result.status).toBe(2);
    expect(result.stderr).toContain("checksum");
    expect(fs.readdirSync(`${dir}/out`)).toEqual([]);
  }, 40_000);

  it("-t stops at a wrong checksum", () => {
    const result = tar(flipped(), "-t");
    expect([result.status, result.stdout]).toEqual([2, "first\n"]);
    expect(result.stderr).toContain("the listing stops here");
  }, 40_000);

  it("-x reads a base-256 size", () => {
    const sized = header("big", { fields: { size: base256(512n, 12) } });
    const result = tar(tarOf(sized, header("payload"), header("after")), "-x", "-C", "out");
    expect([result.status, result.stderr]).toEqual([0, ""]);
    expect(fs.readdirSync(`${dir}/out`).sort()).toEqual(["after", "big"]);
    expect(fs.statSync(`${dir}/out/big`).size).toBe(512);
  }, 40_000);

  it("-t reads a base-256 size on a long-name header, and hides the short name", () => {
    const long = header("././@LongLink", { type: "L", fields: { size: base256(15n, 12) } });
    const result = tar(tarOf(long, data("the/long/name\0\0"), header("short"), header("after")), "-t");
    expect([result.status, result.stdout]).toEqual([2, "after\n"]);
  }, 40_000);

  it("-t lists no short name after a pax header with a base-256 size", () => {
    const pax = header("ext", { type: "x", fields: { size: base256(13n, 12) } });
    const result = tar(tarOf(pax, data("13 path=long\n"), header("short")), "-t");
    expect([result.status, result.stdout]).toEqual([2, ""]);
  }, 40_000);

  it("-x refuses a negative size", () => {
    const result = tar(tarOf(header("neg", { fields: { size: base256(-1n, 12) } })), "-x", "-C", "out");
    expect(result.status).toBe(2);
    expect(result.stderr).toContain("negative size");
    expect(fs.readdirSync(`${dir}/out`)).toEqual([]);
  }, 40_000);

  it("-t shows a large uid that GNU wrote in base-256", () => {
    const result = tar(archive("big-uid"), "-tv");
    expect([result.status, result.stdout]).toEqual([0, "0644 3000000/0       3 f\n"]);
  }, 40_000);

  it("-t lists a file from before 1970, whose time GNU wrote as negative", () => {
    const result = tar(archive("before-1970"), "-t");
    expect([result.status, result.stdout, result.stderr]).toEqual([0, "f\n", ""]);
  }, 40_000);

  it("-x extracts it", () => {
    const result = tar(archive("before-1970"), "-x", "-C", "out");
    expect([result.status, result.stderr]).toEqual([0, ""]);
    expect(fs.readFileSync(`${dir}/out/f`, "utf-8")).toBe("HI\n");
  }, 40_000);

  it("-c refuses a time it cannot write, and writes no archive", () => {
    fs.writeFileSync(`${dir}/old`, "");
    fs.utimesSync(`${dir}/old`, new Date(-1_000_000), new Date(-1_000_000));
    const result = spawnSync(process.execPath, ["--import", TSX, TAR, "-cf", "a.tar", "old"], {
      cwd: dir,
      encoding: "utf-8",
      timeout: 30_000,
    });
    expect(result.status).toBe(2);
    expect(result.stderr).toContain("mtime");
    expect(fs.existsSync(`${dir}/a.tar`)).toBe(false);
  }, 40_000);
});

// ---------------------------------------------------------------------------
// The same rules, in process.
// ---------------------------------------------------------------------------

describe("checksums", () => {
  it("refuses a changed byte before any of its fields are used", () => {
    expect(() => parseHeaderBlock(flipped().subarray(512, 1024))).toThrow(/checksum/);
    expect(listed(flipped())).toEqual(["first"]);
    refused(flipped(), /header at byte 512: .*checksum/);
  });

  it("accepts the old signed sum, as GNU does", () => {
    const block = createHeaderBlock({
      name: "caf\xe9", mode: 0o644, uid: 0, gid: 0, size: 0, mtime: 0, typeflag: "0", linkname: "",
    });
    block.write("caf\u00e9", 0, "utf-8");
    block.fill(0x20, 148, 156);
    const signed = block.reduce((total, byte) => total + (byte > 127 ? byte - 256 : byte), 0);
    block.write(`${signed.toString(8).padStart(6, "0")}\0 `, 148, "latin1");
    expect(parseHeaderBlock(block)?.name).toBe("caf\u00e9");
  });

  it.each([
    ["blank", "        "],
    ["not octal", "12x4\0   "],
  ])("refuses a %s checksum", (_case, field) => {
    const block = header("a");
    block.write(field, 148, "latin1");
    expect(() => parseHeaderBlock(block)).toThrow(/checksum/);
  });
});

describe("numbers", () => {
  const MAX = BigInt(Number.MAX_SAFE_INTEGER);

  it("reads a time before 1970, as far back as a safe integer goes", () => {
    const read = (value: bigint) =>
      parseHeaderBlock(header("a", { fields: { mtime: base256(value, 12) } }))!.mtime;
    expect(read(-1n)).toBe(-1);
    expect(read(-1000n)).toBe(-1000);
    expect(read(-MAX)).toBe(-Number.MAX_SAFE_INTEGER);
    expect(() => read(-MAX - 1n)).toThrow("too low a mtime");
    expect(parseHeaderBlock(archive("before-1970").subarray(0, 512))!.mtime).toBe(-1000);
  });

  it.each(["devmajor", "devminor"])("refuses a negative %s", (field) => {
    const block = header("a");
    base256(-1n, 8).copy(block, field === "devmajor" ? 329 : 337);
    expect(() => parseHeaderBlock(checksummed(block))).toThrow(`negative ${field}`);
  });

  it.each<[Field]>([["mode"], ["uid"], ["gid"], ["size"], ["mtime"]])("reads and bounds %s", (field) => {
    const length = FIELDS[field][1];
    const read = (bytes: Buffer | string) =>
      parseHeaderBlock(header("a", { fields: { [field]: bytes } }))![field];

    expect(read(base256(5n, length))).toBe(5);
    expect(read("  17 \0")).toBe(15);
    expect(read("17")).toBe(15);
    expect(read("")).toBe(0);
    if (field !== "mtime") {
      expect(() => read(base256(-1n, length))).toThrow(`negative ${field}`);
    }
    for (const bad of ["12x", "8", "-1", "1 2", "\x001", "\t7"]) {
      expect(() => read(bad), JSON.stringify(bad)).toThrow(`not a number: its ${field}`);
    }
    if (length === 12) {
      expect(read(base256(MAX, length))).toBe(Number.MAX_SAFE_INTEGER);
      expect(() => read(base256(MAX + 1n, length))).toThrow(`too large a ${field}`);
    } else {
      expect(() => read(base256(1n << 60n, length))).toThrow(`too large a ${field}`);
    }
  });

  it.each(["0", "5", "x", "g", "L", "K"])("checks them on a header of type %s", (type) => {
    const bytes = tarOf(header("a", { type, fields: { uid: "9" } }), header("b"));
    expect(listed(bytes)).toEqual([]);
    expect(problems(bytes)).toEqual([expect.stringContaining("its uid")]);
    refused(bytes, /its uid/);
  });

  it.each(["mtime", "size", "uid", "gid"] as const)("is not written when %s does not fit", (field) => {
    const fields = { name: "a", mode: 0o644, uid: 0, gid: 0, size: 0, mtime: 0, typeflag: "0", linkname: "" };
    for (const value of [-1, 8 ** 11, 1.5]) {
      expect(() => createHeaderBlock({ ...fields, [field]: value })).toThrow(field);
    }
  });

  it("createArchive refuses a time before 1970", () => {
    fs.writeFileSync(`${dir}/old`, "");
    fs.utimesSync(`${dir}/old`, new Date(-1_000_000), new Date(-1_000_000));
    expect(() => createArchive(["old"], dir)).toThrow(/mtime/);
  });
});

describe("where the next header is", () => {
  it("refuses a member larger than what is left, reading nothing past the end", () => {
    const bytes = Buffer.concat([header("a"), header("b", { size: 100_000 }), data("x")]);
    expect(listed(bytes)).toEqual(["a"]);
    expect(problems(bytes)).toEqual([expect.stringContaining("larger than what is left")]);
    refused(bytes, /larger than what is left/);
  });

  // GNU reads no data after these, whatever their size says.
  it.each(["1", "2", "3", "4", "5", "6"])("refuses a size on an entry of type %s", (type) => {
    const bytes = tarOf(header("member", { size: 512, type }), header("inside"), header("after"));
    expect(listed(bytes)).toEqual([]);
    expect(problems(bytes)).toEqual([expect.stringContaining("which has no data")]);
    refused(bytes, /which has no data/);
  });

  it.each<[string, Buffer]>([
    ["another header", Buffer.concat([header("a"), Buffer.alloc(512), header("b"), END])],
    ["junk", Buffer.concat([header("a"), Buffer.alloc(512), data("junk")])],
    ["a few bytes", Buffer.concat([header("a"), Buffer.alloc(512), Buffer.from("junk")])],
  ])("refuses a lone zero block followed by %s", (_case, bytes) => {
    expect(listed(bytes)).toEqual(["a"]);
    refused(bytes, /lone zero block/);
  });

  it("refuses an archive that ends inside a header", () => {
    const bytes = Buffer.concat([header("a"), Buffer.from("junk")]);
    expect(listed(bytes)).toEqual(["a"]);
    refused(bytes, /ends inside a header/);
  });

  it.each<[string, Buffer]>([
    ["two zero blocks", END],
    ["two zero blocks and then anything", Buffer.concat([END, data("junk")])],
    ["one zero block and no more", Buffer.alloc(512)],
    ["one zero block and some zeros", Buffer.alloc(600)],
    ["nothing", Buffer.alloc(0)],
    ["stray zeros", Buffer.alloc(100)],
  ])("ends at %s", (_case, ending) => {
    expect(listed(Buffer.concat([header("a"), ending]))).toEqual(["a"]);
  });
});
