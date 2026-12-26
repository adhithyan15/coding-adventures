/**
 * Tests for chown -- change file owner and group.
 *
 * We test the exported business logic functions: parseOwnerSpec,
 * chownFile, and chownRecursive.
 *
 * Note: Most chown operations require root privileges, so we test
 * the parsing and logic layer. The actual ownership change tests
 * expect permission errors when not running as root.
 */

import { describe, it, expect, beforeEach, afterEach } from "vitest";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import {
  parseOwnerSpec,
  chownFile,
  chownRecursive,
  ChownOptions,
  OwnerSpec,
} from "../src/chown.js";
import { createNodeFs } from "../src/node-safe-fs.js";
import type { Dir, Pinned, SafeFs } from "../src/safe-fs.js";

// ---------------------------------------------------------------------------
// Helpers: temp directory management and default options.
// ---------------------------------------------------------------------------

/** The real adapter: it exists on Linux only, like the tools. */
const safeFs = process.platform === "linux" ? createNodeFs("linux") : (undefined as never);

let tmpDir: string;

function defaultOpts(overrides: Partial<ChownOptions> = {}): ChownOptions {
  return {
    recursive: false,
    verbose: false,
    changes: false,
    silent: false,
    noDereference: false,
    ...overrides,
  };
}

beforeEach(() => {
  tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), "chown-test-"));
});

afterEach(() => {
  fs.rmSync(tmpDir, { recursive: true, force: true });
});

// ---------------------------------------------------------------------------
// parseOwnerSpec: parsing OWNER[:GROUP] strings.
// ---------------------------------------------------------------------------

describe("parseOwnerSpec", () => {
  it("should parse owner only", () => {
    const result = parseOwnerSpec("1000");
    expect(result.uid).toBe(1000);
    expect(result.gid).toBeNull();
  });

  it("should parse owner:group", () => {
    const result = parseOwnerSpec("1000:100");
    expect(result.uid).toBe(1000);
    expect(result.gid).toBe(100);
  });

  it("should parse :group only", () => {
    const result = parseOwnerSpec(":100");
    expect(result.uid).toBeNull();
    expect(result.gid).toBe(100);
  });

  it("should parse owner: (owner only, with colon)", () => {
    const result = parseOwnerSpec("1000:");
    expect(result.uid).toBe(1000);
    expect(result.gid).toBeNull();
  });

  it("should parse legacy dot separator", () => {
    const result = parseOwnerSpec("1000.100");
    expect(result.uid).toBe(1000);
    expect(result.gid).toBe(100);
  });

  it("should parse zero as a valid ID", () => {
    const result = parseOwnerSpec("0:0");
    expect(result.uid).toBe(0);
    expect(result.gid).toBe(0);
  });

  it("should throw for invalid owner", () => {
    expect(() => parseOwnerSpec("abc")).toThrow("invalid user or group");
  });

  it("should throw for negative IDs", () => {
    expect(() => parseOwnerSpec("-1")).toThrow("invalid user or group");
  });

  it("should throw for invalid group after colon", () => {
    expect(() => parseOwnerSpec("1000:abc")).toThrow("invalid user or group");
  });
});

// ---------------------------------------------------------------------------
// chownFile: applying ownership changes.
// ---------------------------------------------------------------------------

describe.runIf(process.platform === "linux")("chownFile", () => {
  it("should stat the file and return current ownership", () => {
    const filePath = path.join(tmpDir, "test.txt");
    fs.writeFileSync(filePath, "hello");

    // Use current user's uid/gid so chown is a no-op.
    const stat = fs.statSync(filePath);
    const spec: OwnerSpec = { uid: stat.uid, gid: stat.gid };

    const result = chownFile(safeFs, filePath, spec, defaultOpts());

    expect(result.filePath).toBe(filePath);
    expect(result.oldUid).toBe(stat.uid);
    expect(result.oldGid).toBe(stat.gid);
    expect(result.changed).toBe(false);
    expect(result.error).toBe(false);
  });

  it("should report 'retained' message when ownership doesn't change", () => {
    const filePath = path.join(tmpDir, "test.txt");
    fs.writeFileSync(filePath, "hello");

    const stat = fs.statSync(filePath);
    const spec: OwnerSpec = { uid: stat.uid, gid: stat.gid };

    const result = chownFile(safeFs, filePath, spec, defaultOpts());

    expect(result.message).toContain("retained");
  });

  it("should keep current uid when spec.uid is null", () => {
    const filePath = path.join(tmpDir, "test.txt");
    fs.writeFileSync(filePath, "hello");

    const stat = fs.statSync(filePath);
    const spec: OwnerSpec = { uid: null, gid: stat.gid };

    const result = chownFile(safeFs, filePath, spec, defaultOpts());

    expect(result.newUid).toBe(stat.uid);
    expect(result.changed).toBe(false);
  });

  it("should keep current gid when spec.gid is null", () => {
    const filePath = path.join(tmpDir, "test.txt");
    fs.writeFileSync(filePath, "hello");

    const stat = fs.statSync(filePath);
    const spec: OwnerSpec = { uid: stat.uid, gid: null };

    const result = chownFile(safeFs, filePath, spec, defaultOpts());

    expect(result.newGid).toBe(stat.gid);
    expect(result.changed).toBe(false);
  });

  it("should handle noDereference option for regular files", () => {
    const filePath = path.join(tmpDir, "test.txt");
    fs.writeFileSync(filePath, "hello");

    const stat = fs.lstatSync(filePath);
    const spec: OwnerSpec = { uid: stat.uid, gid: stat.gid };

    const result = chownFile(safeFs, filePath, spec, defaultOpts({ noDereference: true }));

    expect(result.error).toBe(false);
  });
});

// ---------------------------------------------------------------------------
// chownRecursive: recursive ownership changes.
// ---------------------------------------------------------------------------

describe.runIf(process.platform === "linux")("chownRecursive", () => {
  it("should process directory and all contents", () => {
    // Create directory structure.
    const subDir = path.join(tmpDir, "subdir");
    fs.mkdirSync(subDir);
    fs.writeFileSync(path.join(tmpDir, "file1.txt"), "hello");
    fs.writeFileSync(path.join(subDir, "file2.txt"), "world");

    // Use current ownership (no-op change).
    const stat = fs.statSync(tmpDir);
    const spec: OwnerSpec = { uid: stat.uid, gid: stat.gid };

    const results = chownRecursive(safeFs, tmpDir, spec, defaultOpts());

    // Should have results for tmpDir, file1, subdir, file2.
    expect(results.length).toBeGreaterThanOrEqual(3);
  });

  it("should handle empty directories", () => {
    const spec: OwnerSpec = { uid: null, gid: null };
    const results = chownRecursive(safeFs, tmpDir, spec, defaultOpts());

    // Should have result for the directory itself.
    expect(results.length).toBe(1);
  });
});

// ---------------------------------------------------------------------------
// Privilege: who may give a file away.
//
// Asking the real filesystem would give a different answer under root, so the
// kernel's rule is played by a fake SafeFs: one directory holding one file,
// owned by 1000:1000, where only uid 0 may change the owner.
// ---------------------------------------------------------------------------

function ownedBy1000(processUid: number): SafeFs {
  const pinned = (kind: "file" | "dir"): Pinned => ({
    info: () => ({ kind, dev: 1n, ino: kind === "dir" ? 1n : 2n, mode: 0o755, uid: 1000, gid: 1000, mtimeNs: 0n, atimeNs: 0n }),
    chown: () => {
      if (processUid !== 0) throw new Error("operation not permitted");
    },
    chmod: () => {},
    setTimes: () => {},
    openDir: () => dir,
    close: () => {},
  });
  const dir = {
    list: () => ["f"],
    pin: (name: string) => pinned(name === "d" ? "dir" : "file"),
    close: () => {},
  } as unknown as Dir;
  return { openDir: () => dir };
}

describe("chown privilege", () => {
  const spec: OwnerSpec = { uid: 9999, gid: null };

  it("reports an error when an unprivileged user gives a file away", () => {
    const result = chownFile(ownedBy1000(1000), "f", spec, defaultOpts());

    expect(result).toMatchObject({ error: true, changed: false });
    expect(result.message).toContain("changing ownership");
  });

  it("lets root give a file away", () => {
    const result = chownFile(ownedBy1000(0), "f", spec, defaultOpts());

    expect(result).toMatchObject({ error: false, changed: true, newUid: 9999, newGid: 1000 });
  });

  it("returns a result for every entry even when each one fails", () => {
    const results = chownRecursive(ownedBy1000(1000), "d", spec, defaultOpts());

    expect(results.map((r) => r.error)).toEqual([true, true]);
  });
});
