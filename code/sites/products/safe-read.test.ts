import { mkdtempSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { readRegularFile } from "./safe-read.ts";

describe("readRegularFile", () => {
  it("reads an ordinary file", () => {
    const dir = mkdtempSync(join(tmpdir(), "safe-"));
    writeFileSync(join(dir, "a.md"), "hello");
    expect(readRegularFile(dir, "a.md")).toBe("hello");
  });
  it("refuses a symlink, so a tracked link cannot publish a file outside the repository", () => {
    const dir = mkdtempSync(join(tmpdir(), "safe-"));
    writeFileSync(join(dir, "target.txt"), "secret");
    symlinkSync(join(dir, "target.txt"), join(dir, "link.md"));
    expect(() => readRegularFile(dir, "link.md")).toThrow(/symbolic link/);
  });
});
