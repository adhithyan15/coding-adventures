/**
 * refresh-diagrams.test.ts — the spawn guard rails and envelope validation of
 * the refresh program (MD05 §3.4, §3.9).  Nothing here spawns a process.
 */
import { closeSync, existsSync, lstatSync, mkdirSync, mkdtempSync, openSync, readFileSync, readSync, readdirSync, rmSync, symlinkSync, truncateSync, writeFileSync, writeSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { DEFAULT_BOUNDS, MAX_SOURCE_BYTES, sourceSha256 } from "@coding-adventures/mermaid-diagram-image";
import { envelopeProblem, readEnvelopeCache, resolveExecutable, runRefreshDiagrams, writeEnvelopeCache, type ReadChunk } from "./refresh-diagrams.ts";

function unsupportedSymlinkHost(error: unknown): boolean {
  const code = typeof error === "object" && error !== null && "code" in error ? (error as NodeJS.ErrnoException).code : undefined;
  return process.platform === "win32" && ["EPERM", "EACCES", "ENOTSUP", "EOPNOTSUPP"].includes(code ?? "");
}

describe("refresh source bound", () => {
  it("refuses oversized source before UTF-8 encoding, cache lookup, or process execution", () => {
    const source = "refresh-source-bound-control-" + "x".repeat(MAX_SOURCE_BYTES + 1);
    const NativeEncoder = globalThis.TextEncoder;
    const nativeEncode = NativeEncoder.prototype.encode;
    const originalLog = console.log;
    let encodedOversize = false;
    const output: string[] = [];
    Object.defineProperty(NativeEncoder.prototype, "encode", {
      configurable: true,
      value: function (this: TextEncoder, input?: string): ReturnType<typeof nativeEncode> {
        if (input === source) encodedOversize = true;
        return nativeEncode.call(this, input);
      },
    });
    console.log = (...args: unknown[]) => output.push(args.join(" "));
    try {
      expect(runRefreshDiagrams(true, [{ path: "synthetic/oversized.md", source }])).toBe(1);
      expect(encodedOversize).toBe(false);
      expect(output).toEqual([`REFUSED  synthetic/oversized.md: diagram source is larger than ${MAX_SOURCE_BYTES} bytes`]);
    } finally {
      Object.defineProperty(NativeEncoder.prototype, "encode", { configurable: true, value: nativeEncode });
      console.log = originalLog;
    }
  });
});

describe("envelope cache filesystem boundary", () => {
  const fileName = `${"a".repeat(64)}.envelope.json`;

  it("refuses an oversized regular cache file before calling the reader", () => {
    const root = mkdtempSync(join(tmpdir(), "refresh-cache-large-"));
    try {
      const file = join(root, "code", "sites", "products", "data", "diagrams", fileName);
      mkdirSync(join(root, "code", "sites", "products", "data", "diagrams"), { recursive: true });
      writeFileSync(file, "");
      truncateSync(file, DEFAULT_BOUNDS.maxEnvelopeBytes + 1);
      let readCalls = 0;
      const observeReads: ReadChunk = (fd, buffer, offset, length, position) => {
        readCalls += 1;
        return readSync(fd, buffer, offset, length, position);
      };
      expect(() => readEnvelopeCache(root, file, observeReads)).toThrow(/larger than/);
      expect(readCalls).toBe(0);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("caps reads at one byte over the envelope limit if a regular file grows after fstat", () => {
    const root = mkdtempSync(join(tmpdir(), "refresh-cache-growth-"));
    try {
      const cache = join(root, "code", "sites", "products", "data", "diagrams");
      const file = join(cache, fileName);
      mkdirSync(cache, { recursive: true });
      writeFileSync(file, "small before open");
      let grew = false;
      let observedBytes = 0;
      const growDuringRead: ReadChunk = (fd, buffer, offset, length, position) => {
        if (!grew) {
          grew = true;
          const writer = openSync(file, "r+");
          try {
            const growth = Buffer.alloc(DEFAULT_BOUNDS.maxEnvelopeBytes + 1, 0x61);
            writeSync(writer, growth, 0, growth.length, 0);
          } finally {
            closeSync(writer);
          }
        }
        const bytesRead = readSync(fd, buffer, offset, length, position);
        observedBytes += bytesRead;
        return bytesRead;
      };
      expect(() => readEnvelopeCache(root, file, growDuringRead)).toThrow(/grew beyond/);
      expect(observedBytes).toBe(DEFAULT_BOUNDS.maxEnvelopeBytes + 1);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("creates missing cache directories and refuses to replace an existing file", () => {
    const root = mkdtempSync(join(tmpdir(), "refresh-cache-"));
    try {
      const file = join(root, "code", "sites", "products", "data", "diagrams", fileName);
      expect(readEnvelopeCache(root, file)).toBeNull();
      writeEnvelopeCache(root, file, "first envelope");
      expect(readEnvelopeCache(root, file)).toBe("first envelope");
      expect(() => writeEnvelopeCache(root, file, "replacement")).toThrow(/replace existing/);
      expect(readEnvelopeCache(root, file)).toBe("first envelope");
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("rejects a symlinked cache directory without creating a file outside the checkout", ({ skip }) => {
    const root = mkdtempSync(join(tmpdir(), "refresh-cache-root-"));
    const outside = mkdtempSync(join(tmpdir(), "refresh-cache-outside-"));
    try {
      const data = join(root, "code", "sites", "products", "data");
      const cache = join(data, "diagrams");
      mkdirSync(data, { recursive: true });
      try { symlinkSync(outside, cache, process.platform === "win32" ? "junction" : "dir"); } catch (error) {
        if (unsupportedSymlinkHost(error)) { skip("NOT_RUN: this Windows host cannot create the directory junction required for the symlink control"); return; }
        throw error;
      }
      const file = join(cache, fileName);
      expect(() => writeEnvelopeCache(root, file, "outside write")).toThrow(/symbolic link/);
      expect(existsSync(join(outside, fileName))).toBe(false);
    } finally {
      rmSync(root, { recursive: true, force: true });
      rmSync(outside, { recursive: true, force: true });
    }
  });

  it("rejects a dangling hash-target symlink without creating its outside target", ({ skip }) => {
    const root = mkdtempSync(join(tmpdir(), "refresh-cache-root-"));
    const outside = mkdtempSync(join(tmpdir(), "refresh-cache-outside-"));
    try {
      const cache = join(root, "code", "sites", "products", "data", "diagrams");
      mkdirSync(cache, { recursive: true });
      const file = join(cache, fileName);
      const outsideTarget = join(outside, "sentinel.envelope.json");
      try { symlinkSync(outsideTarget, file, "file"); } catch (error) {
        if (unsupportedSymlinkHost(error)) { skip("NOT_RUN: this Windows host cannot create the dangling file symlink required for the symlink control"); return; }
        throw error;
      }
      expect(() => readEnvelopeCache(root, file)).toThrow(/symbolic link/);
      expect(() => writeEnvelopeCache(root, file, "outside write")).toThrow(/symbolic link/);
      expect(existsSync(outsideTarget)).toBe(false);
      expect(lstatSync(file).isSymbolicLink()).toBe(true);
    } finally {
      rmSync(root, { recursive: true, force: true });
      rmSync(outside, { recursive: true, force: true });
    }
  });
});

describe("resolveExecutable", () => {
  it("requires the variable", () => {
    expect(() => resolveExecutable(undefined)).toThrow(/not set/);
    expect(() => resolveExecutable("")).toThrow(/not set/);
  });
  it("refuses a bare name (no PATH lookup) and relative paths", () => {
    expect(() => resolveExecutable("mermaid-to-diagram-ir")).toThrow(/absolute/);
    expect(() => resolveExecutable("./bin/x")).toThrow(/absolute/);
  });
  it("refuses a missing file or a directory", () => {
    const dir = mkdtempSync(join(tmpdir(), "refresh-"));
    try {
      expect(() => resolveExecutable(join(dir, "nope"))).toThrow(/existing file/);
      expect(() => resolveExecutable(dir)).toThrow(/existing file/);
      const file = join(dir, "bin");
      writeFileSync(file, "");
      expect(resolveExecutable(file)).toBe(file);
    } finally {
      rmSync(dir, { recursive: true });
    }
  });
});

describe("envelopeProblem", () => {
  const dir = resolve(process.cwd(), "data/diagrams");
  it("rejects corrupt and wrong-hash envelopes without throwing", () => {
    expect(envelopeProblem("{not json", "0".repeat(64))).toMatch(/invalid_envelope/);
    expect(envelopeProblem(JSON.stringify({ status: "ok" }), "0".repeat(64))).not.toBeNull();
  });
  it("accepts every committed envelope for its own hash and refuses another", () => {
    const files = readdirSync(dir).filter((f) => f.endsWith(".envelope.json"));
    expect(files.length).toBeGreaterThan(0);
    for (const f of files) {
      const text = readFileSync(join(dir, f), "utf8");
      const hash = f.replace(".envelope.json", "");
      expect(envelopeProblem(text, hash)).toBeNull();
      expect(envelopeProblem(text, sourceSha256("other"))).toMatch(/different source/);
    }
  });
});
