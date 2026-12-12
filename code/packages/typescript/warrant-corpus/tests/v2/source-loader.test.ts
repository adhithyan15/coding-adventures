import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { spawnSync } from "node:child_process";
import test from "node:test";
import { SOURCE_LOADER_SOURCE } from "../../src/v2/source-runtime.ts";

const FLAGS = ["--experimental-strip-types", "--experimental-transform-types", "--experimental-loader"];

function sha(text: string): string {
  return createHash("sha256").update(text).digest("hex");
}

function runSource(
  files: Record<string, string>,
  edges: Array<{ parent: string; specifier: string; target: string }>,
  bootstrapText = `const m = await import(process.env.TEST_ENTRY); console.log(m.answer());\n`,
): { status: number | null; stdout: string; stderr: string } {
  const dir = mkdtempSync(join(realpathSync(tmpdir()), "warrant-v2-loader-"));
  try {
    const source = join(dir, "source");
    const bootstrap = join(dir, "bootstrap.mjs");
    const loader = join(dir, "loader.mjs");
    mkdirSync(source);
    writeFileSync(loader, SOURCE_LOADER_SOURCE);
    for (const [name, text] of Object.entries(files)) writeFileSync(join(source, name), text);
    writeFileSync(bootstrap, bootstrapText);
    const root = `${pathToFileURL(source).href}/`;
    const rows = Object.entries(files).map(([name, text]) => ({ url: new URL(name, root).href, sha256: sha(text) }));
    const entry = new URL("main.ts", root).href;
    const map = {
      bootstrap: pathToFileURL(bootstrap).href,
      root,
      entry,
      files: rows,
      edges: edges.map((edge) => ({ parent: new URL(edge.parent, root).href, specifier: edge.specifier, target: edge.target.startsWith("node:") ? edge.target : new URL(edge.target, root).href })),
    };
    const result = spawnSync(process.execPath, [...FLAGS, pathToFileURL(loader).href, bootstrap], {
      encoding: "utf8",
      env: { ...process.env, WARRANT_V2_SOURCE_MAP: JSON.stringify(map), TEST_ENTRY: entry, TEST_TARGET: new URL("hidden.ts", root).href },
    });
    return { status: result.status, stdout: result.stdout, stderr: result.stderr };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test("source loader runs only a hashed entry and exact mapped source edge", () => {
  const run = runSource(
    { "main.ts": `import { value } from "./value.js"; export function answer() { return value; }\n`, "value.ts": `export const value = 42;\n` },
    [{ parent: "main.ts", specifier: "./value.js", target: "value.ts" }],
  );
  assert.equal(run.status, 0, run.stderr);
  assert.match(run.stdout, /42/);
});

test("source loader rejects an undeclared in-root edge before importing its target", () => {
  const run = runSource(
    { "main.ts": "import './hidden.js'; export function answer() { return 1; }\n", "hidden.ts": "throw new Error('target executed');\n" },
    [],
  );
  assert.notEqual(run.status, 0);
  assert.match(run.stderr, /ERR_WARRANT_SOURCE_UNDECLARED_EDGE/);
  assert.doesNotMatch(run.stderr, /target executed/);
});

test("source loader refuses a mapped file whose bytes drift before evaluation", () => {
  const dir = mkdtempSync(join(realpathSync(tmpdir()), "warrant-v2-loader-drift-"));
  try {
    const source = join(dir, "source");
    const bootstrap = join(dir, "bootstrap.mjs");
    const loader = join(dir, "loader.mjs");
    mkdirSync(source);
    writeFileSync(loader, SOURCE_LOADER_SOURCE);
    const entryText = "export function answer() { return 42; }\n";
    writeFileSync(join(source, "main.ts"), entryText);
    writeFileSync(bootstrap, "const m = await import(process.env.TEST_ENTRY); console.log(m.answer());\n");
    const root = `${pathToFileURL(source).href}/`;
    const entry = new URL("main.ts", root).href;
    const map = { bootstrap: pathToFileURL(bootstrap).href, root, entry, files: [{ url: entry, sha256: sha("export function answer() { return 0; }\n") }], edges: [] };
    const result = spawnSync(process.execPath, [...FLAGS, pathToFileURL(loader).href, bootstrap], {
      encoding: "utf8",
      env: { ...process.env, WARRANT_V2_SOURCE_MAP: JSON.stringify(map), TEST_ENTRY: entry, TEST_TARGET: new URL("hidden.ts", root).href },
    });
    assert.notEqual(result.status, 0);
    assert.match(result.stderr, /ERR_WARRANT_SOURCE_DRIFT/);
    assert.doesNotMatch(result.stdout, /42/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("source loader rejects a relative path that escapes the source root", () => {
  const run = runSource(
    { "main.ts": "import '../outside.js'; export function answer() { return 1; }\n" },
    [],
  );
  assert.notEqual(run.status, 0);
  assert.match(run.stderr, /ERR_WARRANT_SOURCE_OUTSIDE_ROOT/);
});

test("source loader refuses a direct URL to a listed non-entry source file", () => {
  const run = runSource(
    { "main.ts": "export function answer() { return 1; }\n", "hidden.ts": "throw new Error('direct source executed');\n" },
    [],
    "await import(process.env.TEST_TARGET);\n",
  );
  assert.notEqual(run.status, 0);
  assert.match(run.stderr, /ERR_WARRANT_SOURCE_UNDECLARED_EDGE/);
  assert.doesNotMatch(run.stderr, /direct source executed/);
});
