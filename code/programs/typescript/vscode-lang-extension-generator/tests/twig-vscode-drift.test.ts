/**
 * The tracked `twig-vscode` package is what this generator produces today.
 *
 * `code/packages/typescript/twig-vscode` is checked in, but the release
 * workflow deletes it and generates it afresh.  A change made only to the
 * tracked copy therefore never ships, and a change made only to the generator
 * ships without anyone having seen its output (issue #24165).
 *
 *     twig lexer ──▶ twig.spec.json ──▶ this generator ──▶ tracked copy
 *           (twig-parser's tests)          (this file)
 *
 * The language metadata comes from `twig.spec.json` in the tracked package,
 * so that no Rust toolchain is needed here; `twig-parser` has a test that
 * fails when that file no longer matches `twig-spec-dump`.
 *
 * To regenerate after a generator change, run the generator into an empty
 * directory with the flags below and copy over the files it owns.
 */
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { main } from "../src/index.js";

const TRACKED = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "../../../../packages/typescript/twig-vscode",
);

/**
 * Files the generator writes but the repository maintains by hand, because
 * the monorepo builds and tests the package in its own way.
 */
const REPOSITORY_OWNED = new Set([
  ".gitignore",
  "BUILD",
  "BUILD_windows",
  "CHANGELOG.md",
]);

/** The same, for individual keys of `package.json`. */
const REPOSITORY_OWNED_KEYS = ["main", "scripts", "devDependencies"];

/** Directories in which every tracked file must come from the generator. */
const GENERATED_DIRECTORIES = ["src", "syntaxes", "examples"];

function filesUnder(root: string, relative = ""): string[] {
  const directory = path.join(root, relative);
  if (!fs.existsSync(directory)) return [];
  return fs.readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const name = path.posix.join(relative, entry.name);
    return entry.isDirectory() ? filesUnder(root, name) : [name];
  });
}

function comparable(file: string, root: string): string {
  const text = fs.readFileSync(path.join(root, file), "utf-8");
  if (file !== "package.json") return text;
  const manifest = JSON.parse(text) as Record<string, unknown>;
  for (const key of REPOSITORY_OWNED_KEYS) delete manifest[key];
  return JSON.stringify(manifest, null, 2);
}

/** The generator-owned files that differ between `tracked` and `generated`. */
function drift(tracked: string, generated: string): string[] {
  const expected = filesUnder(generated).filter((f) => !REPOSITORY_OWNED.has(f));
  const changed = expected.filter(
    (file) =>
      !fs.existsSync(path.join(tracked, file)) ||
      comparable(file, tracked) !== comparable(file, generated),
  );
  const leftOver = GENERATED_DIRECTORIES.flatMap((d) =>
    filesUnder(tracked, d),
  ).filter((file) => !expected.includes(file));
  return [...changed, ...leftOver].sort();
}

describe("tracked twig-vscode copy", () => {
  let scratch: string;
  let generated: string;

  beforeAll(async () => {
    scratch = fs.mkdtempSync(path.join(os.tmpdir(), "twig-drift-"));
    generated = path.join(scratch, "generated");
    // The flags of release-twig-vscode.yml.
    const status = await main([
      "--language-spec",
      path.join(TRACKED, "twig.spec.json"),
      "--lsp-binary",
      "twig-lsp-server",
      "--dap-binary",
      "twig-dap",
      "--output-dir",
      generated,
      "--description",
      "Twig language support and debugging for Visual Studio Code",
    ]);
    expect(status).toBe(0);
  });

  afterAll(() => {
    fs.rmSync(scratch, { recursive: true, force: true });
  });

  it("matches what the generator produces", () => {
    expect(drift(TRACKED, generated)).toEqual([]);
  });

  it("notices drift (negative control)", () => {
    const copy = path.join(scratch, "drifted");
    for (const file of filesUnder(generated)) {
      fs.mkdirSync(path.dirname(path.join(copy, file)), { recursive: true });
      fs.copyFileSync(path.join(generated, file), path.join(copy, file));
    }
    expect(drift(copy, generated)).toEqual([]);

    const edit = (file: string, change: (text: string) => string): void => {
      const full = path.join(copy, file);
      fs.writeFileSync(full, change(fs.readFileSync(full, "utf-8")));
    };
    const manifest = (key: string) => (text: string) =>
      JSON.stringify({ ...JSON.parse(text), [key]: {} });

    // Repository-owned content may differ.
    edit("package.json", manifest("scripts"));
    edit("BUILD", (text) => `${text}npm test\n`);
    expect(drift(copy, generated)).toEqual([]);

    edit("package.json", manifest("contributes"));
    edit("src/extension.ts", (text) => `${text}// by hand\n`);
    fs.rmSync(path.join(copy, "syntaxes/twig.tmLanguage.json"));
    fs.writeFileSync(path.join(copy, "src/extra.ts"), "");
    expect(drift(copy, generated)).toEqual([
      "package.json",
      "src/extension.ts",
      "src/extra.ts",
      "syntaxes/twig.tmLanguage.json",
    ]);
  });
});
