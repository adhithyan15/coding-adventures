import assert from "node:assert/strict";
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { encodeSessionRequest, prepareSourceMap, releaseSourceMap, runSourceWorker } from "../../src/v2/source-map.ts";
import { deriveCanonicalDepth, validateV2Manifest } from "../../src/v2/manifest.ts";
import { readConfinedBytes, renderJson } from "../../src/jsonio.ts";
import { runObservedSourceV2, validateExampleTfv } from "../../src/v2/source-session.ts";
import { readTypeTable } from "../../src/v2/types.ts";
import { parseV2Binding, validateV2Binding } from "../../src/v2/binding.ts";
import { loadV2Corpus } from "../../src/v2/corpus.ts";
import { firstMissing, firstMissingCodePoint } from "../../src/v2/levels.ts";
import { referenceCrc16 } from "./support.ts";

// Linux x64 must exercise the real worker. A wrong Node version or binary
// on that platform remains a failing test, even though the runner refuses it.
const workerPlatform = process.platform === "linux" && process.arch === "x64";
const unsupportedRuntime = /runtime differs from the reviewed feasibility probe/;

function assertWorkerRefuses(
  map: ReturnType<typeof prepareSourceMap>,
  request: Readonly<Record<string, unknown>>,
): void {
  const bootstrap = fileURLToPath(map.config.bootstrap);
  assert.equal(existsSync(bootstrap), true);
  assert.throws(() => runSourceWorker(map, request), unsupportedRuntime);
  assert.equal(existsSync(bootstrap), false);
}

function copySessionMap(map: ReturnType<typeof prepareSourceMap>): Parameters<typeof runObservedSourceV2>[2] {
  const { root, entry, files, edges } = map.config;
  return { root, entry, files: files.map((file) => ({ ...file })), edges: edges.map((edge) => ({ ...edge })) };
}

// This test double exercises the in-process adapter and manifest checks.
// Only the approved worker path runs the production export.
const fixtureCrcSubject = { crc16CcittFalse: referenceCrc16 };

function fixture(): { dir: string; root: string } {
  const dir = mkdtempSync(join(tmpdir(), "warrant-v2-source-map-"));
  const root = join(dir, "src");
  mkdirSync(root);
  writeFileSync(join(root, "codec.ts"), `import { fail } from "./errors.js"; export const value = fail;\n`);
  writeFileSync(join(root, "errors.ts"), "export const fail = 42;\n");
  return { dir, root };
}

test("source map preflight hashes only listed source files and validates the exact extension map", () => {
  const { dir, root } = fixture();
  let map: ReturnType<typeof prepareSourceMap> | undefined;
  try {
    map = prepareSourceMap({
      sourceRoot: root,
      entry: "codec.ts",
      files: ["codec.ts", "errors.ts"],
      edges: [{ parent: "codec.ts", specifier: "./errors.js", target: "errors.ts" }],
    });
    assert.equal(map.config.files.length, 2);
    assert.equal(map.config.edges.length, 1);
    assert.match(map.fullSourceSha256, /^[0-9a-f]{64}$/);
    assert.equal(map.config.entry, map.entryUrl);
  } finally {
    if (map !== undefined) releaseSourceMap(map);
    rmSync(dir, { recursive: true, force: true });
  }
});

test("source map preflight rejects a mismatched target and unsupported builtin", () => {
  const { dir, root } = fixture();
  let map: ReturnType<typeof prepareSourceMap> | undefined;
  try {
    map = prepareSourceMap({ sourceRoot: root, entry: "codec.ts", files: ["codec.ts", "errors.ts"], edges: [
      { parent: "codec.ts", specifier: "./errors.js", target: "errors.ts" },
    ] });
    assert.throws(() => prepareSourceMap({ sourceRoot: root, entry: "codec.ts", files: ["codec.ts", "errors.ts"], edges: [
      { parent: "codec.ts", specifier: "./errors.js", target: "codec.ts" },
    ] }), /edge target is not the sibling/);
    assert.throws(() => prepareSourceMap({ sourceRoot: root, entry: "codec.ts", files: ["codec.ts", "errors.ts"], edges: [
      { parent: "codec.ts", specifier: "node:fs", target: "node:fs" },
    ] }), /only the measured node:util builtin/);
  } finally {
    if (map !== undefined) releaseSourceMap(map);
    rmSync(dir, { recursive: true, force: true });
  }
});

test("source map refuses a file outside the canonical production inventory", () => {
  const { dir, root } = fixture();
  try {
    writeFileSync(join(root, "helper.test.ts"), "export const hidden = 1;\n");
    assert.throws(() => prepareSourceMap({
      sourceRoot: root,
      entry: "codec.ts",
      files: ["codec.ts", "errors.ts", "helper.test.ts"],
      edges: [{ parent: "codec.ts", specifier: "./errors.js", target: "errors.ts" }],
    }), /absent from the exact production source inventory/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("worker request serialization is bounded and rejects accessors", () => {
  assert.throws(() => encodeSessionRequest({ value: "x".repeat(70_000) }), /size bound/);
  const longName = Object.defineProperty({}, "k".repeat(70_000), { value: 1, enumerable: true });
  assert.throws(() => encodeSessionRequest(longName), /property name exceeds the size bound/);
  const getter = Object.defineProperty({}, "value", { enumerable: true, get: () => 42 });
  assert.throws(() => encodeSessionRequest(getter), /accessor/);
  assert.equal(encodeSessionRequest({ z: 2, a: [true, "ok"] }), '{"a":[true,"ok"],"z":2}');
});

test("confined fixture reads require a no-follow regular file within the root and size bound", () => {
  const root = mkdtempSync(join(tmpdir(), "warrant-v2-confined-read-"));
  const outside = mkdtempSync(join(tmpdir(), "warrant-v2-confined-outside-"));
  const good = join(root, "good.tfv");
  const link = join(root, "link.tfv");
  const other = join(outside, "other.tfv");
  writeFileSync(good, "ok");
  writeFileSync(other, "outside");
  symlinkSync(other, link);
  try {
    assert.equal(new TextDecoder().decode(readConfinedBytes(good, root, 2)), "ok");
    assert.throws(() => readConfinedBytes(link, root, 64), /confined regular file/);
    assert.throws(() => readConfinedBytes(other, root, 64), /confined regular file/);
    assert.throws(() => readConfinedBytes(good, root, 1), /exceeds 1 bytes/);
  } finally {
    rmSync(root, { recursive: true, force: true });
    rmSync(outside, { recursive: true, force: true });
  }
});

test("worker timeout kills the child and removes generated loader/bootstrap files", () => {
  const { dir, root } = fixture();
  const map = prepareSourceMap({ sourceRoot: root, entry: "codec.ts", files: ["codec.ts", "errors.ts"], edges: [
    { parent: "codec.ts", specifier: "./errors.js", target: "errors.ts" },
  ] });
  const bootstrapPath = new URL(map.config.bootstrap);
  const bootstrapFile = fileURLToPath(bootstrapPath);
  try {
    assert.throws(
      () => runSourceWorker(map, {}, 1),
      workerPlatform ? /wall-time bound/ : unsupportedRuntime,
    );
    assert.equal(existsSync(bootstrapFile), false);
  } finally {
    releaseSourceMap(map);
    rmSync(dir, { recursive: true, force: true });
  }
});

test("worker ignores mutations of the public prepared source map and uses its private snapshot", () => {
  const { dir, root } = fixture();
  const map = prepareSourceMap({ sourceRoot: root, entry: "codec.ts", files: ["codec.ts", "errors.ts"], edges: [
    { parent: "codec.ts", specifier: "./errors.js", target: "errors.ts" },
  ] });
  const bootstrapFile = fileURLToPath(map.config.bootstrap);
  try {
    const mutable = map as unknown as {
      rootPath: string;
      fullSourceSha256: string;
      config: { entry: string; edges: Array<{ target: string }> };
    };
    mutable.rootPath = dir;
    mutable.fullSourceSha256 = "0".repeat(64);
    mutable.config.entry = "file:///outside/changed.ts";
    mutable.config.edges[0]!.target = "file:///outside/changed.ts";
    assert.throws(
      () => runSourceWorker(map, {}, 1),
      workerPlatform ? /wall-time bound/ : unsupportedRuntime,
    );
    assert.equal(existsSync(bootstrapFile), false);
  } finally {
    releaseSourceMap(map);
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a mutated public source map still completes the bound production CRC suite in the child", () => {
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../../../../");
  const packageRoot = join(repo, "code/packages/typescript/board-vm-client");
  const corpusDir = join(repo, "code/specs/fixtures/board-vm-crc-warrant-v2");
  const binding = [
    "lane typescript", "package typescript/board-vm-client", "module board_vm_crc",
    "import src/codec.ts", "source src", "seed 0", "depth full", "levels ir.core,ir.fixed,ir.tuple",
    "values Bytes=Uint8Array U16=number", "op crc16 export=crc16CcittFalse args=Uint8Array ret=number", "",
  ].join("\n");
  const host = {
    values: { Bytes: ["Uint8Array"], U16: ["number"] },
    exports: ["crc16CcittFalse"], discriminators: [], immutable: [],
  };
  const map = prepareSourceMap({
    sourceRoot: packageRoot,
    entry: "src/codec.ts",
    files: ["src/codec.ts", "src/errors.ts", "src/validation.ts"],
    edges: [
      { parent: "src/codec.ts", specifier: "./errors.js", target: "src/errors.ts" },
      { parent: "src/codec.ts", specifier: "./validation.js", target: "src/validation.ts" },
      { parent: "src/validation.ts", specifier: "./errors.js", target: "src/errors.ts" },
      { parent: "src/validation.ts", specifier: "node:util", target: "node:util" },
    ],
  });
  try {
    const fixtureMap = copySessionMap(map);
    const mutable = map as unknown as { rootPath: string; fullSourceSha256: string; config: { entry: string; edges: Array<{ target: string }> } };
    mutable.rootPath = tmpdir();
    mutable.fullSourceSha256 = "0".repeat(64);
    mutable.config.entry = "file:///outside/replacement.ts";
    mutable.config.edges[0]!.target = "file:///outside/replacement.ts";
    const request = {
      mode: "all", corpusDir, binding: Buffer.from(binding).toString("base64"), host,
      levels: ["ir.core", "ir.fixed", "ir.tuple"], depth: "full", repoRoot: repo, sourceDir: join(packageRoot, "src"),
    };
    let observed: unknown;
    if (workerPlatform) {
      const result = runSourceWorker(map, request);
      assert.equal(result.status, 0, result.stderr);
      assert.equal(result.signal, null);
      observed = JSON.parse(result.stdout).warrant_v2_session;
    } else {
      assertWorkerRefuses(map, request);
      observed = runObservedSourceV2(request, fixtureCrcSubject, fixtureMap);
    }
    const session = observed as { suites: { id: string; cases: number; calls: number }[]; examples: { id: string }[]; controls: { id: string; state: string; caught_by: string[] }[]; source: string; sourceRoot: string; module: string; exampleCalls: number; manifest: Record<string, unknown>; manifestText: string };
    const { manifest, manifestText, ...summary } = session;
    assert.deepEqual(summary, {
      suites: [{ id: "warrant/board_vm_crc/exhaustive/crc16_singleton", depth: "full", chunks: 1, cases: 256, calls: 256, state: "pass" }],
      examples: [{ id: "warrant/board_vm_crc/example/singleton_zero", op: "crc16", calls: 1, verdict: "pass" }],
      controls: [{ id: "warrant/board_vm_crc/negctl/exhaustive/crc16/xor-lsb", state: "pass", op: "crc16", fault: "xor-lsb", caught_by: ["warrant/board_vm_crc/exhaustive/crc16_singleton"] }],
      source: "codec.ts", sourceRoot: "src", module: "board_vm_crc", exampleCalls: 1, notLive: 0, depth: "full",
    });
    assert.equal(manifest["schema"], "warrant-lane-evidence-v2");
    assert.equal(manifest["depth"], "full");
    assert.deepEqual(manifest["ops"], [{ op: "crc16" }]);
    assert.equal(manifest["tests"] instanceof Array, true);
    assert.equal((manifest["tests"] as Record<string, unknown>[]).length, 3);
    const exhaustive = (manifest["tests"] as Record<string, unknown>[]).find((row) => row["kind"] === "exhaustive") as Record<string, unknown>;
    assert.equal(exhaustive["calls"], 256);
    assert.deepEqual(exhaustive["chunks"], [{ index: 0, cases: 256, calls: 256, inputs_sha256: "5161eff4987bbababd3528291059fb0bd657978fa9aa2cd0032c7a817dc5fe5a", expected_sha256: "7f2d4e5c7a9316e110c6ea7655cf4b640e9ac73b8dc04d9880a8e31afe85a0d5" }]);
    assert.equal(typeof manifestText, "string");
    assert.equal(manifestText, renderJson(manifest));
    assert.equal((manifest["tests"] as Record<string, unknown>[]).find((row) => row["kind"] === "negctl")?.["verdict"], "pass");
    const rawCorpus = JSON.parse(readFileSync(join(corpusDir, "corpus.json"), "utf8")) as Record<string, unknown>;
    const sourceSha256 = manifest["source_sha256"];
    if (typeof sourceSha256 !== "string") throw new Error("source_sha256 is text");
    const bindingBytes = Buffer.from(binding);
    const normalizedBinding = validateV2Binding(parseV2Binding(bindingBytes), { types: rawCorpus["types"], ops: rawCorpus["ops"] }, host);
    const context = { rawCorpus, corpusDir, repoRoot: repo, sourceDir: join(packageRoot, "src"), sourceSha256,
      corpusBytes: new Uint8Array(readFileSync(join(corpusDir, "corpus.json"))), casesBytes: new Uint8Array(readFileSync(join(corpusDir, "cases.tfv"))),
      specBytes: new Uint8Array(readFileSync(join(repo, String(manifest["spec"])))), bindingBytes: new Uint8Array(bindingBytes), binding: normalizedBinding, host,
      tests: manifest["tests"] as Record<string, unknown>[], requestedDepth: "full" as const, depth: "full" as const, notLive: 0,
      conformance: { sha256: manifest["conformance_sha256"] as string, run: manifest["conformance_run"] as Record<string, number> } };
    assert.equal(renderJson(validateV2Manifest(Buffer.from(renderJson(manifest)), context)), renderJson(manifest));
    const slimBindingBytes = Buffer.from(binding.replace("depth full", "depth slim"));
    const slimBinding = validateV2Binding(parseV2Binding(slimBindingBytes), { types: rawCorpus["types"], ops: rawCorpus["ops"] }, host);
    const coincidentSlimContext = { ...context, bindingBytes: new Uint8Array(slimBindingBytes), binding: slimBinding, requestedDepth: "slim" as const };
    const coincidentSlimManifest = structuredClone(manifest) as Record<string, unknown>;
    coincidentSlimManifest["binding_sha256"] = createHash("sha256").update(slimBindingBytes).digest("hex");
    assert.equal(renderJson(validateV2Manifest(Buffer.from(renderJson(coincidentSlimManifest)), coincidentSlimContext)), renderJson(coincidentSlimManifest));
    assert.throws(() => validateV2Manifest(Buffer.from(renderJson(manifest)), { ...context, requestedDepth: "slim" }), /requested depth matches the validated binding/);
    const wrongCoincidentDepth = structuredClone(coincidentSlimManifest) as Record<string, unknown>;
    wrongCoincidentDepth["depth"] = "slim";
    assert.throws(() => validateV2Manifest(Buffer.from(renderJson(wrongCoincidentDepth)), coincidentSlimContext), /suite chunk selection|independently selected validated session inputs/);
    const multiChunkCorpus = JSON.parse(readFileSync(join(repo, "code/specs/fixtures/wasm-leb128-warrant-v2/corpus.json"), "utf8")) as Record<string, unknown>;
    assert.equal(deriveCanonicalDepth(multiChunkCorpus, normalizedBinding.levels, "full"), "full");
    assert.equal(deriveCanonicalDepth(multiChunkCorpus, normalizedBinding.levels, "slim"), "slim");
    const diagnosticVersion = structuredClone(manifest) as Record<string, unknown>;
    (diagnosticVersion["toolchain"] as Record<string, unknown>)["version"] = "another-diagnostic-version";
    assert.equal(renderJson(validateV2Manifest(Buffer.from(renderJson(diagnosticVersion)), context)), renderJson(diagnosticVersion));
    const extraKey = { ...manifest, forged: true };
    assert.throws(() => validateV2Manifest(Buffer.from(renderJson(extraKey)), context), /closed key set/);
    const missingKey = { ...manifest } as Record<string, unknown>;
    delete missingKey["cases_sha256"];
    assert.throws(() => validateV2Manifest(Buffer.from(renderJson(missingKey)), context), /closed key set/);
    const stale = structuredClone(manifest) as Record<string, unknown>;
    (stale["tests"] as Record<string, unknown>[])[1]!["calls"] = 257;
    assert.throws(() => validateV2Manifest(Buffer.from(renderJson(stale)), context), /counts reconcile with selected chunks/);
    const wrongType = structuredClone(manifest) as Record<string, unknown>;
    (wrongType["tests"] as Record<string, unknown>[])[1]!["calls"] = "256";
    assert.throws(() => validateV2Manifest(Buffer.from(renderJson(wrongType)), context), /non-negative integer/);
    const tfv = readFileSync(join(corpusDir, "cases.tfv"));
    validateExampleTfv(rawCorpus, new Uint8Array(tfv), readTypeTable(rawCorpus["types"]));
    assert.throws(() => validateExampleTfv(rawCorpus, new Uint8Array(Buffer.from(tfv.toString().replace("I57840", "I57841"))), readTypeTable(rawCorpus["types"])), /cases.tfv expected value differs/);
    const impossible = structuredClone(manifest) as Record<string, unknown>;
    (((impossible["tests"] as Record<string, unknown>[])[1]!["chunks"] as Record<string, unknown>[])[0] as Record<string, unknown>)["index"] = 7;
    assert.throws(() => validateV2Manifest(Buffer.from(renderJson(impossible)), context), /chunk rows match the corpus-selected chunk file commitments/);
    const missingIdentity = structuredClone(manifest) as Record<string, unknown>;
    (missingIdentity["tests"] as Record<string, unknown>[]).pop();
    assert.throws(() => validateV2Manifest(Buffer.from(renderJson(missingIdentity)), context), /exactly cover the corpus/);
    const forged = structuredClone(manifest) as Record<string, unknown>;
    (forged["conformance_run"] as Record<string, number>)["json"] += 1;
    assert.throws(() => validateV2Manifest(Buffer.from(renderJson(forged)), context), /independently assembled session expectation/);
    const forgedContext = { ...context, conformance: { sha256: "0".repeat(64), run: { ...context.conformance.run, json: context.conformance.run.json + 1 } } };
    assert.throws(() => validateV2Manifest(Buffer.from(renderJson(forged)), forgedContext), /conformance is independently re-executed/);
    const staleIdentity = structuredClone(manifest) as Record<string, unknown>;
    staleIdentity["cases_sha256"] = "0".repeat(64);
    assert.throws(() => validateV2Manifest(Buffer.from(renderJson(staleIdentity)), context), /independently assembled session expectation/);
    const invertedControl = structuredClone(manifest) as Record<string, unknown>;
    const controlRow = (invertedControl["tests"] as Record<string, unknown>[]).find((row) => row["kind"] === "negctl")!;
    controlRow["verdict"] = "not-applicable";
    assert.throws(() => validateV2Manifest(Buffer.from(renderJson(invertedControl)), context), /live controls are applicable/);
    const omittedLevel = structuredClone(manifest) as Record<string, unknown>;
    omittedLevel["levels"] = ["ir.core", "ir.fixed"];
    assert.throws(() => validateV2Manifest(Buffer.from(renderJson(omittedLevel)), context), /independently selected validated session inputs/);
    assert.match(readFileSync(join(packageRoot, "src/codec.ts"), "utf8"), /crc16CcittFalse/);
  } finally {
    releaseSourceMap(map);
  }
});

test("all-session preflight refuses an import outside the bound subtree before evaluation", () => {
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../../../../");
  const packageRoot = join(repo, "code/packages/typescript/board-vm-client");
  const corpusDir = join(repo, "code/specs/fixtures/board-vm-crc-warrant-v2");
  const sourceRoot = join(packageRoot, "src");
  const narrow = join(sourceRoot, "__warrant_preflight_narrow");
  const entryName = "__warrant_preflight_narrow/entry.ts";
  const outsideName = "__warrant_preflight_outside.ts";
  const outsidePath = join(sourceRoot, outsideName);
  const observedStatus = 43;
  mkdirSync(narrow);
  writeFileSync(join(narrow, "entry.ts"), `import "../${outsideName.replace(/\.ts$/, ".js")}"; export const crc16CcittFalse = (_bytes: Uint8Array): number => 0;\n`);
  writeFileSync(outsidePath, `process.exit(${observedStatus});\n`);
  const map = prepareSourceMap({ sourceRoot: packageRoot, entry: `src/${entryName}`, files: [`src/${entryName}`, `src/${outsideName}`], edges: [
    { parent: `src/${entryName}`, specifier: `../${outsideName.replace(/\.ts$/, ".js")}`, target: `src/${outsideName}` },
  ] });
  const binding = [
    "lane typescript", "package typescript/board-vm-client", "module board_vm_crc",
    `import src/${entryName}`, "source src/__warrant_preflight_narrow", "seed 0", "depth full", "levels ir.core,ir.fixed,ir.tuple",
    "values Bytes=Uint8Array U16=number", "op crc16 export=crc16CcittFalse args=Uint8Array ret=number", "",
  ].join("\n");
  const host = { values: { Bytes: ["Uint8Array"], U16: ["number"] }, exports: ["crc16CcittFalse"], discriminators: [], immutable: [] };
  try {
    const request = {
      mode: "all", corpusDir, binding: Buffer.from(binding).toString("base64"), host,
      levels: ["ir.core", "ir.fixed", "ir.tuple"], depth: "full", repoRoot: repo,
      sourceDir: join(sourceRoot, "__warrant_preflight_narrow"),
    };
    if (workerPlatform) {
      assert.throws(() => runSourceWorker(map, request), /every executable import is hash-bound inside the declared source subtree/);
    } else {
      assertWorkerRefuses(map, request);
      assert.throws(
        () => runObservedSourceV2(request, fixtureCrcSubject, copySessionMap(map)),
        /every executable imported source is inside the declared source inventory/,
      );
    }
    // If the excluded subject is evaluated, the child exits with observedStatus.
  } finally {
    releaseSourceMap(map);
    rmSync(join(sourceRoot, "__warrant_preflight_narrow"), { recursive: true, force: true });
    rmSync(outsidePath, { force: true });
  }
});

test("manifest missing-level order is code-point based while kit diagnostics keep their own precedence", () => {
  assert.equal(firstMissing(["ir.data", "ir.list"], new Set()), "ir.list");
  assert.equal(firstMissingCodePoint(["ir.data", "ir.list"], new Set()), "ir.data");
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../../../../");
  const dir = join(repo, "code/specs/fixtures/indian-music-theory-warrant-v2");
  const loaded = loadV2Corpus(dir, ["ir.core", "ir.fixed", "ir.tuple"]);
  const dataControl = loaded.controls.find((row) => row.state === "not-live" && row.level === "ir.data");
  assert.ok(dataControl, "a generator-valid data fault is deferred at ir.data from its actual expressions and op types");
});

test("corpus reader defers the exact nested typed-match reach and rejects a missing declaration", () => {
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../../../../");
  const source = join(repo, "code/specs/fixtures/board-vm-crc-warrant-v2");
  const dir = mkdtempSync(join(tmpdir(), "warrant-v2-nested-match-reach-"));
  try {
    cpSync(source, dir, { recursive: true });
    const corpusPath = join(dir, "corpus.json");
    const raw = JSON.parse(readFileSync(corpusPath, "utf8")) as Record<string, unknown>;
    const suites = raw["suites"] as Record<string, unknown>[];
    const suite = suites[0]!;
    const inner = ["match", ["ok", ["lit", true]], [
      [["ok", ["wild"]], ["lit", true]], [["err_any"], ["lit", false]],
    ]];
    const originalBody = JSON.stringify(suite["body"]);
    const originalOracle = JSON.stringify(suite["oracle"]);
    suite["admit"] = ["match", inner, [[["wild"], ["lit", true]]]];
    suite["requires"] = ["ir.core", "ir.data", "ir.fixed", "ir.tuple"];
    raw["levels"] = [...new Set([...(raw["levels"] as string[]), "ir.data", "ir.tuple"])].sort();
    writeFileSync(corpusPath, renderJson(raw));
    const deferred = loadV2Corpus(dir, ["ir.core", "ir.fixed", "ir.tuple"]).suites.find((row) => row.id === suite["id"]);
    assert.deepEqual(deferred && { state: deferred.state, level: deferred.level }, { state: "not-live", level: "ir.data" });
    assert.equal(JSON.stringify(suite["body"]), originalBody);
    assert.equal(JSON.stringify(suite["oracle"]), originalOracle);

    // R9 rejects this suite before the later document-level union check.
    suite["requires"] = ["ir.core", "ir.fixed", "ir.tuple"];
    writeFileSync(corpusPath, renderJson(raw));
    assert.throws(() => loadV2Corpus(dir, ["ir.core", "ir.fixed", "ir.tuple"]), /exact R9 full expression reach/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("session writer and manifest checker preserve nested deferred match reach", () => {
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../../../../");
  const packageRoot = join(repo, "code/packages/typescript/board-vm-client");
  const sourceCorpus = join(repo, "code/specs/fixtures/board-vm-crc-warrant-v2");
  const corpusDir = mkdtempSync(join(repo, "code/specs/fixtures/.warrant-v2-manifest-nested-match-"));
  cpSync(sourceCorpus, corpusDir, { recursive: true });
  const corpusPath = join(corpusDir, "corpus.json");
  const rawCorpus = JSON.parse(readFileSync(corpusPath, "utf8")) as Record<string, unknown>;
  const suite = (rawCorpus["suites"] as Record<string, unknown>[])[0]!;
  const yes = ["lit", true];
  const no = ["lit", false];
  const inner = ["match", ["ok", yes], [[["ok", ["wild"]], yes], [["err_any"], no]]];
  suite["admit"] = ["match", inner, [[["wild"], yes]]];
  suite["requires"] = ["ir.core", "ir.data", "ir.fixed", "ir.tuple"];
  const fault = (rawCorpus["faults"] as Record<string, unknown>[])[0]!;
  fault["expr"] = ["match", yes, [[["wild"], ["var", "result"]]]];
  fault["requires"] = ["ir.data", "ir.tuple"];
  (rawCorpus["controls"] as Record<string, unknown>[])[0]!["requires"] = ["ir.data", "ir.tuple"];
  rawCorpus["levels"] = [...new Set([...(rawCorpus["levels"] as string[]), "ir.data", "ir.tuple"])].sort();
  writeFileSync(corpusPath, renderJson(rawCorpus));

  const binding = [
    "lane typescript", "package typescript/board-vm-client", "module board_vm_crc",
    "import src/codec.ts", "source src", "seed 0", "depth full", "levels ir.core,ir.fixed,ir.tuple",
    "values Bytes=Uint8Array U16=number", "op crc16 export=crc16CcittFalse args=Uint8Array ret=number", "",
  ].join("\n");
  const host = { values: { Bytes: ["Uint8Array"], U16: ["number"] }, exports: ["crc16CcittFalse"], discriminators: [], immutable: [] };
  const bindingBytes = Buffer.from(binding);
  const map = prepareSourceMap({ sourceRoot: packageRoot, entry: "src/codec.ts", files: ["src/codec.ts", "src/errors.ts", "src/validation.ts"], edges: [
    { parent: "src/codec.ts", specifier: "./errors.js", target: "src/errors.ts" },
    { parent: "src/codec.ts", specifier: "./validation.js", target: "src/validation.ts" },
    { parent: "src/validation.ts", specifier: "./errors.js", target: "src/errors.ts" },
    { parent: "src/validation.ts", specifier: "node:util", target: "node:util" },
  ] });
  try {
    const request = { mode: "all", corpusDir, binding: bindingBytes.toString("base64"), host,
      levels: ["ir.core", "ir.fixed", "ir.tuple"], depth: "full", repoRoot: repo, sourceDir: join(packageRoot, "src") };
    let observed: unknown;
    if (workerPlatform) {
      const result = runSourceWorker(map, request);
      assert.equal(result.status, 0, result.stderr);
      observed = JSON.parse(result.stdout).warrant_v2_session;
    } else {
      assertWorkerRefuses(map, request);
      observed = runObservedSourceV2(request, fixtureCrcSubject, copySessionMap(map));
    }
    const session = observed as { manifest: Record<string, unknown>; manifestText: string; notLive: number };
    assert.equal(session.notLive, 2);
    const manifestRows = session.manifest["tests"] as Record<string, unknown>[];
    const manifestSuite = manifestRows.find((row) => row["kind"] === "exhaustive")!;
    assert.deepEqual({ verdict: manifestSuite["verdict"], level: manifestSuite["level"] }, { verdict: "not-live", level: "ir.data" });
    const manifestControl = manifestRows.find((row) => row["kind"] === "negctl")!;
    assert.deepEqual({ verdict: manifestControl["verdict"], level: (manifestControl["applicable"] as Record<string, unknown>)["level"] },
      { verdict: "not-live", level: "ir.data" });
    const sourceSha256 = session.manifest["source_sha256"] as string;
    const normalized = validateV2Binding(parseV2Binding(bindingBytes), { types: rawCorpus["types"], ops: rawCorpus["ops"] }, host);
    const context = { rawCorpus, corpusDir, repoRoot: repo, sourceDir: join(packageRoot, "src"), sourceSha256,
      corpusBytes: new Uint8Array(readFileSync(corpusPath)), casesBytes: new Uint8Array(readFileSync(join(corpusDir, "cases.tfv"))),
      specBytes: new Uint8Array(readFileSync(join(repo, String(session.manifest["spec"])))), bindingBytes: new Uint8Array(bindingBytes),
      binding: normalized, host, tests: session.manifest["tests"] as Record<string, unknown>[], requestedDepth: "full" as const,
      depth: "full" as const, notLive: session.notLive,
      conformance: { sha256: session.manifest["conformance_sha256"] as string, run: session.manifest["conformance_run"] as Record<string, number> } };
    assert.equal(renderJson(validateV2Manifest(Buffer.from(session.manifestText), context)), session.manifestText);
  } finally {
    releaseSourceMap(map);
    rmSync(corpusDir, { recursive: true, force: true });
  }
});

test("corpus reader rejects an extra declared level that the checked expression does not reach", () => {
  const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../../../../../");
  const source = join(repo, "code/specs/fixtures/board-vm-crc-warrant-v2");
  const dir = mkdtempSync(join(tmpdir(), "warrant-v2-extra-requires-"));
  cpSync(source, dir, { recursive: true });
  const raw = JSON.parse(readFileSync(join(dir, "corpus.json"), "utf8")) as Record<string, unknown>;
  const suite = (raw["suites"] as Record<string, unknown>[])[0]!;
  suite["requires"] = ["ir.core", "ir.data", "ir.fixed"];
  raw["levels"] = ["ir.core", "ir.data", "ir.fixed"];
  writeFileSync(join(dir, "corpus.json"), renderJson(raw));
  try {
    assert.throws(() => loadV2Corpus(dir, ["ir.core", "ir.fixed", "ir.tuple", "ir.data"]), /exact R9 full expression reach/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
