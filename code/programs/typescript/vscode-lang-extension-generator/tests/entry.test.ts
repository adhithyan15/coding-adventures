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
    expect(fs.readdirSync(root).sort()).toEqual(["x-vscode", "x.spec.json"]);
  });

  const flags = (out: string): string[] => [
    "--language-id", "x", "--language-name", "X", "--file-extensions", ".x",
    "--dap-binary", "d", "--output-dir", out,
  ];

  for (const [shape, suffix] of [["a link", ""], ["a link spelled with a slash", "/"]]) {
    it(`CWE-59: refuses ${shape} and leaves the outside file byte-identical`, () => {
      const outside = path.join(root, "outside");
      fs.mkdirSync(outside);
      const bytes = Buffer.from([0, 255, 10, 13, 65]);
      fs.writeFileSync(path.join(outside, "package.json"), bytes);
      const link = path.join(root, "out");
      // "junction" matters on Windows only.
      fs.symlinkSync(outside, link, "junction");

      const result = run(...flags(link + suffix));
      expect(result.status).toBe(1);
      expect(result.stderr).toContain("symbolic link or junction");
      expect(fs.readdirSync(outside)).toEqual(["package.json"]);
      expect(fs.readFileSync(path.join(outside, "package.json")).equals(bytes)).toBe(true);
      expect(fs.readdirSync(root).sort()).toEqual(["out", "outside"]);
    });
  }

  it("CWE-59: refuses a link to an empty directory and a dangling link", () => {
    fs.mkdirSync(path.join(root, "empty"));
    for (const target of ["empty", "nowhere"]) {
      const link = path.join(root, `to-${target}`);
      fs.symlinkSync(path.join(root, target), link, "junction");
      expect(run(...flags(link)).status).toBe(1);
    }
    expect(fs.readdirSync(path.join(root, "empty"))).toEqual([]);
    expect(fs.existsSync(path.join(root, "nowhere"))).toBe(false);
  });

  it("creates missing parents and leaves no staging directory", () => {
    const out = path.join(root, "a", "b", "x-vscode");
    expect(run(...flags(out)).status).toBe(0);
    expect(fs.readdirSync(path.dirname(out))).toEqual(["x-vscode"]);
  });

  it("refuses an output path below a file", () => {
    fs.writeFileSync(path.join(root, "f"), "mine");
    const result = run(...flags(path.join(root, "f", "out")));
    expect(result.status).toBe(1);
    expect(fs.readFileSync(path.join(root, "f"), "utf-8")).toBe("mine");
  });

  it("CWE-400: the real reader stops at 1 MiB", () => {
    const spec = path.join(root, "big.json");
    fs.writeFileSync(spec, " ".repeat(1024 * 1024 + 1));
    const result = run("--language-spec", spec, "--output-dir", path.join(root, "out"));
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("larger than 1048576 bytes");
  });

  it("CWE-703: a real filesystem error exits 1 and leaves nothing", () => {
    // The name itself fits in a file name; the staging name built on it does
    // not.  (A failed *write* and its cleanup: see security.test.ts.)
    const result = run(...flags(path.join(root, "o".repeat(240))));
    expect(result.status).toBe(1);
    expect(result.stderr).toContain("ENAMETOOLONG");
    expect(fs.readdirSync(root)).toEqual([]);
  });

  it("prints help", () => {
    const result = run("--help");
    expect(result.status).toBe(0);
    expect(result.stdout).toContain("output-dir");
  });
});
