/**
 * Explicit trusted build/pack boundary. All inputs are this package's fixed
 * files and pinned development tools; all outputs live in one owned directory.
 * The finite tar subset is checked against exact expected files before writes.
 */
import test from "node:test";
import assert from "node:assert/strict";
import { chmodSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, isAbsolute, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { gunzipSync } from "node:zlib";
import ts from "typescript";

const root = fileURLToPath(new URL("../../", import.meta.url));
function read(path: string, maximum = 262144): Buffer {
  const stat = lstatSync(path);
  assert.ok(stat.isFile() && !stat.isSymbolicLink() && stat.size <= maximum);
  const bytes = readFileSync(path); assert.equal(bytes.length, stat.size); return bytes;
}
function run(argv: string[], cwd: string, timeout: number): string {
  const result = spawnSync(process.execPath, argv, { cwd, timeout, maxBuffer: 65536, shell: false, encoding: "utf8" });
  assert.equal(result.error, undefined, "fixed trusted child completed within bounds");
  assert.equal(result.status, 0, result.stderr); return result.stdout;
}
function octal(bytes: Buffer): number {
  const text = bytes.toString("ascii").replace(/[\u0000 ]+$/g, "").replace(/^ +/, "");
  assert.match(text, /^[0-7]+$/);
  const value = parseInt(text, 8); assert.ok(Number.isSafeInteger(value) && value <= 1048576); return value;
}
function unpackExact(archive: Buffer, expected: Map<string, Buffer>): Map<string, Buffer> {
  const tar = gunzipSync(archive, { maxOutputLength: 1048576 });
  const files = new Map<string, Buffer>(); let at = 0, terminated = false;
  while (at + 512 <= tar.length) {
    const header = tar.subarray(at, at + 512);
    if (header.every(byte => byte === 0)) {
      assert.ok(tar.length - at >= 1024 && tar.subarray(at).every(byte => byte === 0));
      terminated = true; break;
    }
    let checksum = 0;
    for (let i = 0; i < 512; i++) checksum += i >= 148 && i < 156 ? 32 : header[i];
    assert.equal(checksum, octal(header.subarray(148, 156)));
    assert.ok(header[156] === 0 || header[156] === 48, "only regular file entries");
    assert.ok(header.subarray(345, 500).every(byte => byte === 0), "no prefix path extension");
    const rawName = header.subarray(0, 100);
    assert.ok(rawName.every(byte => byte < 128));
    const name = rawName.toString("ascii").replace(/\u0000+$/g, "");
    assert.ok(name.startsWith("package/"));
    const local = name.slice(8);
    assert.ok(expected.has(local) && !files.has(local), "exact unique expected artifact path");
    const size = octal(header.subarray(124, 136)), end = at + 512 + size;
    assert.ok(end <= tar.length);
    const content = Buffer.from(tar.subarray(at + 512, end));
    assert.deepEqual(content, expected.get(local), "packed bytes match this actual build/source");
    files.set(local, content);
    assert.ok(files.size <= 64);
    at += 512 + Math.ceil(size / 512) * 512;
  }
  assert.ok(terminated); assert.equal(files.size, expected.size); return files;
}
function compiledGraph(stage: string): void {
  const nodes = new Map<string, string[]>();
  for (const name of ["index", "host", "internal", "bytes", "errors"]) {
    const path = join(stage, "dist", name + ".js");
    const source = ts.createSourceFile(path, read(path).toString("utf8"), ts.ScriptTarget.Latest, true, ts.ScriptKind.JS);
    const edges: string[] = [];
    function visit(node: ts.Node): void {
      if ((ts.isImportDeclaration(node) || ts.isExportDeclaration(node)) && node.moduleSpecifier) {
        assert.ok(ts.isStringLiteral(node.moduleSpecifier));
        const specifier = node.moduleSpecifier.text;
        assert.match(specifier, /^\.\/(?:internal|bytes|errors)\.js$/);
        edges.push(resolve(dirname(path), specifier));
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
    const path = pending.pop()!;
    if (seen.has(path)) continue;
    assert.ok(nodes.has(path)); seen.add(path); pending.push(...nodes.get(path)!);
  }
  assert.equal(seen.size, 5);
  assert.equal([...seen].filter(path => path === join(stage, "dist/internal.js")).length, 1);
}

test("actual packed bytes have a closed one-instance graph and foreign compiled copies refuse", () => {
  const work = mkdtempSync(join(root, ".pack-test-")); chmodSync(work, 0o700);
  try {
    const stage = join(work, "stage"), destination = join(work, "packed");
    mkdirSync(stage, { mode: 0o700 }); mkdirSync(destination, { mode: 0o700 });
    const metadata = ["package.json", "README.md", "CHANGELOG.md", "required_capabilities.json"];
    const expected = new Map<string, Buffer>();
    for (const name of metadata) {
      const value = read(join(root, name)); expected.set(name, value);
      writeFileSync(join(stage, name), value, { flag: "wx", mode: 0o600 });
    }
    run([join(root, "node_modules/typescript/bin/tsc"), "-p", join(root, "tsconfig.json"),
      "--outDir", join(stage, "dist")], root, 10000);
    for (const name of readdirSync(join(stage, "dist"))) {
      assert.match(name, /^(?:index|host|internal|bytes|errors)\.(?:js|d\.ts)$/);
      expected.set("dist/" + name, read(join(stage, "dist", name)));
    }
    assert.equal(expected.size, 14);
    compiledGraph(stage);
    const npm = process.env.npm_execpath;
    assert.ok(npm && isAbsolute(npm), "npm script supplies its explicit selected CLI");
    read(npm);
    const packed = JSON.parse(run([npm, "pack", "--ignore-scripts", "--offline", "--json",
      "--cache", join(work, "npm-cache"), "--pack-destination", destination], stage, 20000));
    assert.ok(Array.isArray(packed) && packed.length === 1);
    assert.equal(packed[0].filename, "coding-adventures-capability-registry-0.1.0.tgz");
    const files = unpackExact(read(join(destination, packed[0].filename), 1048576), expected);
    const sourceManifest = JSON.parse(expected.get("package.json")!.toString("utf8"));
    const shippedManifest = JSON.parse(files.get("package.json")!.toString("utf8"));
    assert.deepEqual(shippedManifest, sourceManifest);
    for (const key of ["dependencies", "peerDependencies", "optionalDependencies", "bundleDependencies", "bundledDependencies"]) {
      assert.equal(Object.keys(shippedManifest[key] ?? {}).length, 0);
    }
    assert.deepEqual(Object.keys(shippedManifest.exports), [".", "./host"]);
    assert.ok(![...files.keys()].some(name => name.includes("tests") || name.includes("node_modules")));
    const copies = ["a", "b"].map(name => join(work, name));
    for (const copy of copies) {
      mkdirSync(copy, { mode: 0o700 });
      for (const [name, content] of files) {
        const path = join(copy, name); mkdirSync(dirname(path), { recursive: true, mode: 0o700 });
        writeFileSync(path, content, { flag: "wx", mode: 0o600 });
      }
    }
    const stdout = run([join(root, "tests/fixtures/packed-driver.mjs"), ...copies], root, 10000);
    assert.equal(stdout, "packed-copy-controls: passed\n");
  } finally {
    rmSync(work, { recursive: true });
  }
});
