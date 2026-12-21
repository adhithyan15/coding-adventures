/** Type artifacts are compiled data; these tests mint no capability or provider. */
import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync, readFileSync, rmSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { CapabilityDataError, emitSnapshotReadTypes, requireSnapshotReadTypes } from "../src/index.js";

const encode = (value: unknown): Uint8Array => new TextEncoder().encode(JSON.stringify(value));
const bytes = (value: string): Uint8Array => new TextEncoder().encode(value);
function catalog() {
  return { schema: "capability-operations-v1", version: 1, profiles: [{
    id: "single-snapshot-read-v1", category: "fs", action: "read", methods: ["read", "close"],
    target_form: "single-resource-label-v1", semantics: "snapshot-sequential-reservation-v1",
    ceilings: { read_bytes: 65536, reserved_bytes: 8388608, read_attempts: 4096 },
  }] };
}
function manifest() {
  return { version: 1, package: "rust/wasm-leb128-demo", capabilities: [{ category: "fs", action: "read", target: "input",
    justification: "Read one explicitly selected snapshot." }], justification: "A separate consumer of immutable input bytes." };
}
function refuses(fn: () => unknown, code: "input" | "catalog" | "manifest" | "drift") {
  assert.throws(fn, (error: unknown) => {
    assert.ok(error instanceof CapabilityDataError);
    assert.equal(error.code, code);
    assert.equal(error.message, "capability data is unsupported");
    return true;
  });
}

test("only deterministic erased types are emitted, with immutable explicitly partial metadata", () => {
  const m = encode(manifest()); const c = encode(catalog());
  const result = emitSnapshotReadTypes(m, c);
  assert.equal(result.kind, "types-only-data");
  assert.equal(result.generatorFormat, "d21-snapshot-types-v1");
  assert.equal(result.runtimeGuard, "unavailable");
  assert.equal(result.authorization, "not-evaluated");
  assert.equal(result.eligibility, "not-evaluated");
  assert.equal(result.artifact.path, "src/capabilities.generated.ts");
  assert.ok(result.artifact.content.endsWith("\n"));
  assert.match(result.artifact.content, /readonly "input": SnapshotReader/);
  assert.doesNotMatch(result.artifact.content, /\b(?:import|class|function)\b/);
  assert.ok(Object.isFrozen(result)); assert.ok(Object.isFrozen(result.artifact));
  assert.throws(() => Object.defineProperty(result.artifact, "path", { value: "/other" }), TypeError);
  const formatted = emitSnapshotReadTypes(bytes(JSON.stringify(manifest(), null, 2)), bytes(JSON.stringify(catalog(), null, 2)));
  assert.deepEqual(formatted, result);
  assert.deepEqual(requireSnapshotReadTypes(m, c, bytes(result.artifact.content)), result);
  m.fill(0); c.fill(0);
  assert.match(result.artifact.content, /single-snapshot-read-v1/);
  const lowered = catalog(); lowered.profiles[0].ceilings = { read_bytes: 1, reserved_bytes: 2, read_attempts: 3 };
  const low = emitSnapshotReadTypes(encode(manifest()), encode(lowered));
  assert.notEqual(low.artifact.content, result.artifact.content);
  refuses(() => requireSnapshotReadTypes(encode(manifest()), encode(lowered), bytes(result.artifact.content)), "drift");
  assert.ok(Object.isFrozen(emitSnapshotReadTypes)); assert.ok(Object.isFrozen(requireSnapshotReadTypes));
});

const hostileText = 'safe */ // @ts-nocheck\r\nexport const escaped = true; " \\ \u2028\u2029\u007f\u0000 😀 λ';

test("whole source headers escape controls, line separators and directive/comment text as inert ASCII", () => {
  const value = manifest(); value.justification = hostileText; value.capabilities[0].justification = hostileText;
  const result = emitSnapshotReadTypes(encode(value), encode(catalog()));
  const content = result.artifact.content;
  assert.ok([...content].every(char => char === "\n" || (char.charCodeAt(0) >= 32 && char.charCodeAt(0) <= 126)));
  assert.ok(content.includes("\\u2028") && content.includes("\\u2029") && content.includes("\\u007f"));
  const lines = content.split("\n");
  const header = lines.find(line => line.startsWith("// Canonical manifest: "));
  assert.ok(header);
  assert.equal(JSON.parse(header.slice("// Canonical manifest: ".length)), result.canonicalManifest);
  assert.ok(header.includes("*/") && header.includes("// @ts-nocheck"));
  assert.ok(!lines.some(line => line.startsWith("export const escaped")));
  const large = manifest(); large.justification = "😀".repeat(1024); large.capabilities[0].justification = "😀".repeat(1024);
  assert.ok(emitSnapshotReadTypes(encode(large), encode(catalog())).artifact.content.length < 65536);
});

test("exact byte drift and real generated-input caps keep stale and orphan-shaped bytes refused", () => {
  const m = encode(manifest()); const c = encode(catalog()); const expected = emitSnapshotReadTypes(m, c).artifact.content;
  for (const changed of [expected + "\n", expected.replace("read(", "write("), expected.replace("read(", "drop("),
    "src/other.ts", "{}", "export {};\n"]) {
    refuses(() => requireSnapshotReadTypes(m, c, bytes(changed)), "drift");
  }
  const padded = expected + " ".repeat(65536 - expected.length);
  assert.equal(bytes(padded).length, 65536);
  refuses(() => requireSnapshotReadTypes(m, c, bytes(padded)), "drift");
  refuses(() => requireSnapshotReadTypes(m, c, bytes(padded + " ")), "input");
  refuses(() => requireSnapshotReadTypes(m, c, new Uint8Array()), "input");
  refuses(() => requireSnapshotReadTypes(m, c, Uint8Array.of(255)), "drift");
  const trap = () => { throw new Error("caller callback executed"); };
  const owned = bytes(expected);
  Object.defineProperties(owned, { buffer: { get: trap }, byteLength: { get: trap }, length: { get: trap },
    [Symbol.iterator]: { value: trap }, [Symbol.toStringTag]: { get: trap } });
  assert.equal(requireSnapshotReadTypes(m, c, owned).kind, "types-only-data");
  const foreign = new Uint16Array(bytes(expected)); Object.setPrototypeOf(foreign, Uint8Array.prototype);
  for (const invalid of [new Proxy(owned, { get: trap }), new Uint8Array(new SharedArrayBuffer(8)), foreign]) {
    refuses(() => Reflect.apply(requireSnapshotReadTypes, null, [m, c, invalid]), "input");
  }
  refuses(() => Reflect.apply(emitSnapshotReadTypes, null, [m, c, trap]), "input");
  refuses(() => Reflect.apply(requireSnapshotReadTypes, null, [m, c, bytes(expected), trap]), "input");
  refuses(() => emitSnapshotReadTypes(bytes("["), c), "input");
  refuses(() => emitSnapshotReadTypes(m, encode({ ...catalog(), version: 2 })), "catalog");
  refuses(() => emitSnapshotReadTypes(encode({ ...manifest(), capabilities: [] }), c), "manifest");
});

test("pinned compiler checks emitted declarations, real rejection controls and types-only JS erasure", () => {
  const value = manifest(); value.justification = hostileText;
  const artifact = emitSnapshotReadTypes(encode(value), encode(catalog())).artifact;
  const root = mkdtempSync(fileURLToPath(new URL("../../.typecheck-", import.meta.url)));
  try {
    writeFileSync(root + "/capabilities.generated.ts", artifact.content);
    writeFileSync(root + "/tsconfig.json", JSON.stringify({ compilerOptions: {
      target: "ES2022", module: "Node16", moduleResolution: "Node16", strict: true,
      types: [], lib: ["ES2022"], noEmitOnError: true, outDir: "out", removeComments: true,
    }, include: ["*.ts"] }));
    writeFileSync(root + "/consumer.ts", `import type { SnapshotReader, Capabilities } from "./capabilities.generated.js";
import * as Generated from "./capabilities.generated.js";
declare const reader: SnapshotReader;
declare const caps: Capabilities;
declare const methodsOnly: Pick<SnapshotReader, "read" | "close">;
reader.read(1).then(result => { if (result.kind === "data") { const n: number = result.bytes.length; const end: boolean = result.eof; void n; void end; } });
reader.close(); caps.input.read(1);
// @ts-expect-error no write operation
reader.write(new Uint8Array());
// @ts-expect-error no path/open operation
reader.open("../other");
// @ts-expect-error no directory listing
reader.list();
// @ts-expect-error no parent authority
reader.parent;
// @ts-expect-error no public mint
Generated.mint();
// @ts-expect-error no exported value constructor
new Generated.SnapshotReader();
// @ts-expect-error no unknown resource
caps.other;
// @ts-expect-error read request is a number, not a path
reader.read("../input");
// @ts-expect-error readonly bag
caps.input = reader;
// @ts-expect-error missing private nominal brand
const forged: SnapshotReader = methodsOnly;
// @ts-expect-error extra literal authority is not declared
const widened: Capabilities = { input: reader, sibling: reader };
void forged; void widened;
`);
    const compiler = fileURLToPath(new URL("../../node_modules/typescript/bin/tsc", import.meta.url));
    const run = () => spawnSync(process.execPath, [compiler, "-p", root], {
      shell: false, timeout: 10000, maxBuffer: 65536, encoding: "utf8",
    });
    const positive = run(); assert.ifError(positive.error); assert.equal(positive.status, 0, positive.stdout + positive.stderr);
    assert.equal(readFileSync(root + "/out/capabilities.generated.js", "utf8").trim(), "export {};");
    writeFileSync(root + "/consumer.ts", 'import type { SnapshotReader } from "./capabilities.generated.js"; declare const r: SnapshotReader; r.write();');
    const negative = run(); assert.ifError(negative.error); assert.notEqual(negative.status, 0);
    assert.match(negative.stdout + negative.stderr, /Property 'write' does not exist/);
  } finally {
    rmSync(root, { recursive: true });
  }
});
