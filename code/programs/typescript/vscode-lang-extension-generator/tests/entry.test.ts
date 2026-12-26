/**
 * The entry point, run as the program it is: it is the one place where the
 * ports meet the real filesystem and streams, so it is checked end to end.
 * The logic itself is tested against fakes in the other files.
 */
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, it } from "@coding-adventures/test-bootstrap";

const HERE = path.dirname(fileURLToPath(import.meta.url));

function run(...args: string[]) {
  return spawnSync(
    process.execPath,
    [
      "--experimental-transform-types",
      "--import", new URL("./resolve-ts.mjs", import.meta.url).href,
      path.join(HERE, "..", "src", "index.ts"),
      ...args,
    ],
    { encoding: "utf-8", timeout: 60_000 },
  );
}

describe("entry point", () => {
  let root: string;

  beforeEach(() => {
    root = fs.mkdtempSync(path.join(os.tmpdir(), "vscode-ext-gen-entry-"));
  });

  afterEach(() => {
    fs.rmSync(root, { recursive: true, force: true });
  });

  it("generates into a real directory from a real spec file, then refuses to repeat", () => {
    const spec = path.join(root, "x.spec.json");
    fs.writeFileSync(spec, JSON.stringify({ languageId: "x", languageName: "X", fileExtensions: ["x"] }));
    const out = path.join(root, "x-vscode");
    const args = ["--language-spec", spec, "--dap-binary", "x-dap", "--output-dir", out];

    const first = run(...args);
    expect(first.status).toBe(0);
    expect(first.stdout).toContain("Wrote X VS Code extension");
    expect(fs.existsSync(path.join(out, "src", "dap.ts"))).toBe(true);

    const second = run(...args);
    expect(second.status).toBe(1);
    expect(second.stderr).toContain("refusing to clobber");
  });

  it("prints help", () => {
    const result = run("--help");
    expect(result.status).toBe(0);
    expect(result.stdout).toContain("output-dir");
  });
});
