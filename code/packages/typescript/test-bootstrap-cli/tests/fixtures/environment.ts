/**
 * Asserts that the environment a test sees was built from nothing (VER38
 * section 9.4).  Run by tests/e2e.test.ts with a marker in the parent.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import process from "node:process";

// What Node or the operating system adds on its own, per platform.
const ADDED: Record<string, string[]> = {
  linux: [],
  darwin: ["__CF_USER_TEXT_ENCODING"],
  win32: [
    "HOMEDRIVE", "HOMEPATH", "LOGONSERVER", "PATH", "SYSTEMDRIVE", "SYSTEMROOT",
    "TEMP", "TMP", "USERDOMAIN", "USERNAME", "USERPROFILE", "WINDIR",
  ],
};

describe("environment", () => {
  it("holds nothing of the caller's", () => {
    const allowed = new Set([...(ADDED[process.platform] ?? []), "NODE_V8_COVERAGE"]);
    const extra = Object.keys(process.env).filter(
      (name) => !name.startsWith("NODE_TEST_") && !allowed.has(name.toUpperCase()),
    );
    expect(extra).toEqual([]);
    expect(process.env["TF_CLI_MARKER"]).toBeUndefined();
    if (process.platform === "win32") {
      expect(process.env["USERNAME"]).toBe("");
      expect(process.env["PATH"]).toBe("");
    }
  });
});
