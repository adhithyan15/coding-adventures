/** Fixed trusted source-build fixture; no registry/generated guard is adopted. */
import test from "node:test";
import assert from "node:assert/strict";
import { closeSync, constants, fstatSync, lstatSync, mkdirSync, mkdtempSync, openSync, readFileSync, readSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { spawnSync } from "node:child_process";
import ts from "typescript";

// These nine literals must also occur in the exact repository input boundary.
const inputs = ["package-lock.json", "package.json", "required_capabilities.json", "src/bytes.ts", "src/errors.ts", "src/host.ts", "src/index.ts", "src/internal.ts", "tsconfig.json"] as const;
const root = fileURLToPath(new URL("../../", import.meta.url));
/** Cooperative final-component identity checks, not hostile source confinement. */
function fixedInput(url: URL): Uint8Array {
  let descriptor: number | undefined;
  try {
    const before = lstatSync(url);
    if (!before.isFile() || before.size < 1 || before.size > 65536) throw new Error();
    descriptor = openSync(url, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0));
    const opened = fstatSync(descriptor);
    if (!opened.isFile() || opened.dev !== before.dev || opened.ino !== before.ino || opened.size !== before.size) throw new Error();
    const buffer = new Uint8Array(65537); let filled = 0;
    while (filled < buffer.length) {
      const count = readSync(descriptor, buffer, filled, buffer.length - filled, null);
      if (count === 0) break; filled += count;
    }
    const after = fstatSync(descriptor), selected = lstatSync(url);
    if (filled !== opened.size || filled > 65536 || !selected.isFile() || after.size !== opened.size
        || after.mtimeMs !== opened.mtimeMs || after.ctimeMs !== opened.ctimeMs
        || selected.dev !== opened.dev || selected.ino !== opened.ino) throw new Error();
    return buffer.slice(0, filled);
  } catch { throw new Error("registry fixture input is unavailable"); }
  finally {
    if (descriptor !== undefined) {
      try { closeSync(descriptor); } catch { throw new Error("registry fixture input is unavailable"); }
    }
  }
}
function fixedInputs(base: URL): Map<string, Uint8Array> {
  const result = new Map<string, Uint8Array>(); let total = 0;
  for (const name of inputs) {
    const value = fixedInput(new URL(name, base)); total += value.length;
    if (total > 524288) throw new Error("registry fixture input is unavailable");
    result.set(name, value);
  }
  return result;
}
/** A copied config is data, not permission to discover outside the nine inputs. */
function assertCompilerProfile(value: unknown): void {
  assert.deepEqual(value, { compilerOptions: {
    target: "ES2022", module: "Node16", moduleResolution: "Node16", strict: true,
    skipLibCheck: true, forceConsistentCasingInFileNames: true, declaration: true,
    noEmitOnError: true, outDir: "dist", rootDir: "src", lib: ["ES2022"], types: [],
  }, include: ["src/**/*.ts"] });
}
function run(argv: string[], cwd: string): string {
  const r = spawnSync(process.execPath, argv, { cwd, shell: false, timeout: 10000, maxBuffer: 65536, encoding: "utf8" });
  assert.equal(r.error, undefined); assert.equal(r.status, 0, r.stdout + r.stderr); return r.stdout;
}
function graph(stage: string): void {
  const expected = ["bytes", "errors", "host", "index", "internal"].flatMap(n => [n + ".d.ts", n + ".js"]).sort();
  assert.deepEqual(readdirSync(join(stage, "dist")).sort(), expected);
  const nodes = new Map<string, string[]>();
  for (const name of ["bytes", "errors", "host", "index", "internal"]) {
    const path = join(stage, "dist", name + ".js"), edges: string[] = [];
    const source = ts.createSourceFile(path, readFileSync(path, "utf8"), ts.ScriptTarget.Latest, true, ts.ScriptKind.JS);
    function visit(node: ts.Node): void {
      if ((ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) && node.moduleSpecifier) {
        assert.ok(ts.isStringLiteral(node.moduleSpecifier));
        assert.match(node.moduleSpecifier.text, /^\.\/(?:internal|bytes|errors)\.js$/);
        edges.push(resolve(dirname(path), node.moduleSpecifier.text));
      }
      if (ts.isCallExpression(node)) {
        assert.notEqual(node.expression.kind, ts.SyntaxKind.ImportKeyword);
        if (ts.isIdentifier(node.expression)) assert.ok(!["require", "eval", "Function"].includes(node.expression.text));
      }
      if (ts.isNewExpression(node) && ts.isIdentifier(node.expression)) assert.notEqual(node.expression.text, "Function");
      ts.forEachChild(node, visit);
    }
    visit(source); nodes.set(path, edges);
  }
  const seen = new Set<string>(), pending = [join(stage, "dist/index.js"), join(stage, "dist/host.js")];
  while (pending.length) {
    const path = pending.pop()!; if (seen.has(path)) continue;
    assert.ok(nodes.has(path)); seen.add(path); pending.push(...nodes.get(path)!);
  }
  assert.equal(seen.size, 5);
}

test("fixed registry input acquisition enforces actual file and aggregate byte ceilings", () => {
  const work = mkdtempSync(join(root, ".registry-input-bounds-"));
  try {
    writeFileSync(join(work, "at-cap"), new Uint8Array(65536));
    assert.equal(fixedInput(pathToFileURL(join(work, "at-cap"))).length, 65536);
    writeFileSync(join(work, "over-cap"), new Uint8Array(65537));
    writeFileSync(join(work, "empty"), new Uint8Array()); mkdirSync(join(work, "directory"));
    for (const name of ["over-cap", "empty", "directory", "missing"]) {
      assert.throws(() => fixedInput(pathToFileURL(join(work, name))), { message: "registry fixture input is unavailable" });
    }
    for (const name of inputs) {
      const path = join(work, name); mkdirSync(dirname(path), { recursive: true }); writeFileSync(path, new Uint8Array(65536));
    }
    assert.throws(() => fixedInputs(pathToFileURL(work + "/")), { message: "registry fixture input is unavailable" });
    // The exact aggregate ceiling is attainable with these nine inert files.
    writeFileSync(join(work, inputs[0]), new Uint8Array(1));
    writeFileSync(join(work, inputs[1]), new Uint8Array(65535));
    assert.equal([...fixedInputs(pathToFileURL(work + "/")).values()].reduce((n, b) => n + b.length, 0), 524288);
    writeFileSync(join(work, inputs[1]), new Uint8Array(65536));
    assert.throws(() => fixedInputs(pathToFileURL(work + "/")), { message: "registry fixture input is unavailable" });
  } finally { rmSync(work, { recursive: true }); }
});

test("copied compiler configuration cannot expand the declared source or output boundary", () => {
  const profile = () => ({ compilerOptions: { target: "ES2022", module: "Node16", moduleResolution: "Node16",
    strict: true, skipLibCheck: true, forceConsistentCasingInFileNames: true, declaration: true,
    noEmitOnError: true, outDir: "dist", rootDir: "src", lib: ["ES2022"], types: [] }, include: ["src/**/*.ts"] });
  assertCompilerProfile(profile());
  const value = profile();
  for (const changed of [
    { ...value, extends: "../../outside.json" }, { ...value, files: ["../../outside.ts"] },
    { ...value, include: ["../../**/*.ts"] },
    ...[{ outDir: "../escape" }, { rootDir: "../../" }, { types: ["node"] },
      { plugins: [{ name: "outside" }] }, { allowJs: true }].map(option => ({ ...value, compilerOptions: { ...value.compilerOptions, ...option } })),
  ]) assert.throws(() => assertCompilerProfile(changed), { name: "AssertionError" });
});

test("nine actual declared registry source/config/metadata inputs build one real memory-context graph", () => {
  const selected = fixedInputs(new URL("../../../capability-registry/", import.meta.url));
  const parse = (name: string) => JSON.parse(new TextDecoder().decode(selected.get(name)!));
  const pkg = parse("package.json"), lock = parse("package-lock.json"), manifest = parse("required_capabilities.json");
  assert.equal(pkg.name, "@coding-adventures/capability-registry"); assert.equal(pkg.version, "0.2.0");
  assert.equal(pkg.type, "module"); assert.equal(pkg.main, "dist/index.js"); assert.equal(pkg.types, "dist/index.d.ts");
  assertCompilerProfile(parse("tsconfig.json"));
  assert.equal(lock.version, pkg.version); assert.equal(lock.packages[""].version, pkg.version);
  assert.deepEqual(pkg.exports, { ".": "./dist/index.js", "./host": "./dist/host.js" });
  for (const key of ["dependencies", "peerDependencies", "optionalDependencies", "bundleDependencies", "bundledDependencies"]) {
    assert.equal(Object.keys(pkg[key] ?? {}).length, 0); assert.equal(Object.keys(lock.packages[""][key] ?? {}).length, 0);
  }
  assert.equal(manifest.version, 1); assert.equal(manifest.package, "typescript/capability-registry");
  assert.deepEqual(manifest.capabilities, []);
  const own = JSON.parse(new TextDecoder().decode(fixedInput(new URL("../../package-lock.json", import.meta.url))));
  assert.deepEqual(lock.packages[""].devDependencies, own.packages[""].devDependencies);
  assert.deepEqual(pkg.devDependencies, own.packages[""].devDependencies);
  for (const name of ["@types/node", "typescript", "undici-types"]) assert.deepEqual(lock.packages["node_modules/" + name], own.packages["node_modules/" + name]);
  assert.deepEqual(Object.keys(lock.packages).sort(), ["", "node_modules/@types/node", "node_modules/typescript", "node_modules/undici-types"]);
  const work = mkdtempSync(join(root, ".registry-input-build-"));
  try {
    for (const [name, bytes] of selected) {
      const path = join(work, name); mkdirSync(dirname(path), { recursive: true, mode: 0o700 });
      writeFileSync(path, bytes, { flag: "wx", mode: 0o600 });
    }
    run([join(root, "node_modules/typescript/bin/tsc"), "-p", work], root);
    graph(work);
    assert.equal(run([join(root, "tests/fixtures/registry-input-driver.mjs"), work], root), "registry-input-controls: passed\n");
  } finally { rmSync(work, { recursive: true }); }
});
