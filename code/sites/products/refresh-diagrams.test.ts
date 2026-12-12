/**
 * refresh-diagrams.test.ts — the spawn guard rails and envelope validation of
 * the refresh program (MD05 §3.4, §3.9).  Nothing here spawns a process.
 */
import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { sourceSha256 } from "@coding-adventures/mermaid-diagram-image";
import { envelopeProblem, resolveExecutable } from "./refresh-diagrams.ts";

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
