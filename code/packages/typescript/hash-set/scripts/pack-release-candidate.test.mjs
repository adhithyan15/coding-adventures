import assert from "node:assert/strict";
import { mkdtemp, mkdir, readFile, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { stageReleaseCandidate } from "./pack-release-candidate.mjs";

async function fixture(t) {
  const root = await mkdtemp(join(tmpdir(), "hash-set-release-test-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  const source = join(root, "hash-set");
  const output = join(root, "out");
  await mkdir(join(source, "dist"), { recursive: true });
  await mkdir(join(root, "hash-map"));
  const manifest = {
    name: "@coding-adventures/hash-set", version: "0.1.0", description: "test fixture",
    type: "module", main: "dist/index.js", types: "dist/index.d.ts",
    exports: { ".": { types: "./dist/index.d.ts", import: "./dist/index.js" } },
    license: "MIT", author: "example",
    dependencies: { "@coding-adventures/hash-map": "file:../hash-map" },
    devDependencies: { "@coding-adventures/test-bootstrap": "file:../test-bootstrap" },
    scripts: { test: "node --test" },
  };
  await writeFile(join(source, "package.json"), JSON.stringify(manifest));
  await writeFile(join(root, "hash-map", "package.json"), JSON.stringify({ name: "@coding-adventures/hash-map", version: "0.3.0" }));
  await writeFile(join(source, "dist", "index.js"), "export const value = 1;\n");
  await writeFile(join(source, "dist", "index.d.ts"), "export declare const value: number;\n");
  await writeFile(join(source, "README.md"), "readme\n");
  await writeFile(join(source, "CHANGELOG.md"), "changelog\n");
  return { root, source, output, manifest };
}

test("stages a fresh whitelisted manifest and leaves source intact", async t => {
  const { source, output, manifest } = await fixture(t);
  const first = await stageReleaseCandidate({ sourceDir: source, outputDir: output });
  const second = await stageReleaseCandidate({ sourceDir: source, outputDir: output });
  assert.notEqual(first, second);
  const staged = JSON.parse(await readFile(join(first, "package.json"), "utf8"));
  assert.deepEqual(staged.dependencies, { "@coding-adventures/hash-map": "^0.3.0" });
  assert.equal(staged.scripts, undefined);
  assert.equal(staged.devDependencies, undefined);
  assert.deepEqual(staged.files, ["dist", "README.md", "CHANGELOG.md"]);
  assert.equal(await readFile(join(first, "dist", "index.js"), "utf8"), "export const value = 1;\n");
  assert.equal(await readFile(join(first, "CHANGELOG.md"), "utf8"), "changelog\n");
  assert.deepEqual(JSON.parse(await readFile(join(source, "package.json"), "utf8")), manifest);
});

test("rejects an unreviewed source runtime dependency", async t => {
  const { source, output, manifest } = await fixture(t);
  manifest.dependencies.other = "file:../other";
  await writeFile(join(source, "package.json"), JSON.stringify(manifest));
  await assert.rejects(stageReleaseCandidate({ sourceDir: source, outputDir: output }), /runtime dependency closure changed/);
});

test("rejects an unreviewed public export", async t => {
  const { source, output, manifest } = await fixture(t);
  manifest.exports["./internal"] = "./dist/internal.js";
  await writeFile(join(source, "package.json"), JSON.stringify(manifest));
  await assert.rejects(stageReleaseCandidate({ sourceDir: source, outputDir: output }), /unexpected HashSet exports/);
});

test("rejects a drifted HashMap version and missing build", async t => {
  const { root, source, output } = await fixture(t);
  await writeFile(join(root, "hash-map", "package.json"), JSON.stringify({ name: "@coding-adventures/hash-map", version: "0.4.0" }));
  await assert.rejects(stageReleaseCandidate({ sourceDir: source, outputDir: output }), /version is not 0.3.0/);
  await writeFile(join(root, "hash-map", "package.json"), JSON.stringify({ name: "@coding-adventures/hash-map", version: "0.3.0" }));
  await rm(join(source, "dist", "index.d.ts"));
  await assert.rejects(stageReleaseCandidate({ sourceDir: source, outputDir: output }), /ENOENT/);
});

test("refuses to stage inside the source package", async t => {
  const { source } = await fixture(t);
  await assert.rejects(stageReleaseCandidate({ sourceDir: source, outputDir: join(source, "candidate") }), /outside the source package/);
});

test("rejects a symlink in built output", { skip: process.platform === "win32" }, async t => {
  const { source, output } = await fixture(t);
  await symlink("index.js", join(source, "dist", "shortcut.js"));
  await assert.rejects(stageReleaseCandidate({ sourceDir: source, outputDir: output }), /nonregular entry/);
});
