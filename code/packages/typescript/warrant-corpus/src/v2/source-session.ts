/** The child-side half of a source-bound v2 Warrant session. */
import { basename, join, relative, resolve, sep } from "node:path";
import { lstatSync, realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { bindingSnapshotForSubject, corpusSourceSnapshot, loadV2Corpus, runObservedSuite } from "./corpus.ts";
import { parseV2Binding, readV2BindingHost, validateV2Binding, type V2BindingHost } from "./binding.ts";
import { makeV2Subject, type V2Subject } from "./subject.ts";
import { readConfinedBytes } from "../jsonio.ts";
import { readOp } from "./ir.ts";
import { readTypeTable } from "./types.ts";
import { decodeJson, streamBytes } from "./values.ts";
import { compileFault } from "./faults.ts";
import { checkWork } from "./corpus.ts";
import { buildV2Manifest } from "./manifest.ts";
import { readSourceTree, sourceDigest } from "../manifest.ts";
import { runConformance } from "./conformance.ts";
import { ObservedSemanticMismatch } from "./chunks.ts";
import { resolve as resolvePath } from "node:path";
import { decodeTfv, valuesEqual } from "./values.ts";
import { parseTfv } from "../tfv.ts";
import { createHash } from "node:crypto";

type SourceMap = { root: string; entry: string; files: { url: string; sha256: string }[]; edges: { parent: string; specifier: string; target: string }[] };
type Request = { mode: "suite" | "all"; corpusDir: string; binding: string; host: unknown; suiteId?: string; levels: string[]; depth: "full" | "slim"; repoRoot?: string; sourceDir?: string };

function refuse(message: string): never { throw new Error(`source-session: ${message}`); }
function plain(value: unknown): value is Record<string, unknown> { return typeof value === "object" && value !== null && !Array.isArray(value) && (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null); }
function inside(root: string, target: string): boolean { const rel = relative(root, target); return rel !== "" && rel !== ".." && !rel.startsWith(`..${sep}`) && !rel.startsWith(sep); }
function hash(bytes: Uint8Array): string { return createHash("sha256").update(bytes).digest("hex"); }

export function validateExampleTfv(raw: Record<string, unknown>, casesBytes: Uint8Array, typeTable: ReturnType<typeof readTypeTable>): void {
  let text: string;
  try { text = new TextDecoder("utf-8", { fatal: true }).decode(casesBytes); }
  catch { return refuse("cases.tfv is not valid UTF-8"); }
  const records = parseTfv(text);
  const examples = raw["examples"];
  const ops = raw["ops"] as Record<string, Record<string, unknown>>;
  if (!Array.isArray(examples) || records.length !== examples.length) return refuse("cases.tfv record count differs from examples");
  records.forEach(([recordId, fields], index) => {
    const example = examples[index] as Record<string, unknown>;
    const opName = example["op"];
    if (recordId !== example["id"] || typeof opName !== "string") return refuse("cases.tfv order or identity differs from examples");
    const op = readOp(opName, ops[opName]);
    const expectedKeys = new Set(["op", "expect", ...op.params.map((param) => param.name)]);
    if (op.widthParams.length > 0) expectedKeys.add("width");
    if (fields.size !== expectedKeys.size || [...fields.keys()].some((key) => !expectedKeys.has(key))) return refuse("cases.tfv fields differ from the op signature");
    const tfvOp = fields.get("op");
    if (tfvOp?.[0] !== "text" || tfvOp[1] !== opName) return refuse("cases.tfv op differs from examples");
    const args = example["args"];
    if (!Array.isArray(args) || args.length !== op.params.length) return refuse("example arguments differ from op signature");
    op.params.forEach((param, argIndex) => {
      const tfv = fields.get(param.name);
      if (tfv === undefined || !valuesEqual(decodeTfv(tfv, param.ty, typeTable), decodeJson(args[argIndex], param.ty, typeTable))) return refuse("cases.tfv argument differs from examples");
    });
    const expected = fields.get("expect");
    if (expected === undefined || !valuesEqual(decodeTfv(expected, op.ret, typeTable), decodeJson(example["expected"], op.ret, typeTable))) return refuse("cases.tfv expected value differs from examples");
    if (op.widthParams.length > 0) return refuse("examples with width parameters are not implemented by this lane");
  });
}

/** Called only by the measured bootstrap after the loader has verified the imported module bytes. */
export function runObservedSourceV2(raw: unknown, namespace: Record<string, unknown>, sourceMap: SourceMap): unknown {
  if (!plain(raw) || !["binding,corpusDir,depth,host,levels,mode", "binding,corpusDir,depth,host,levels,mode,suiteId", "binding,corpusDir,depth,host,levels,mode,repoRoot,sourceDir", "binding,corpusDir,depth,host,levels,mode,repoRoot,sourceDir,suiteId"].includes(Object.keys(raw).sort().join(",")) ||
      (raw.mode !== "suite" && raw.mode !== "all") || typeof raw.corpusDir !== "string" || typeof raw.binding !== "string" ||
      (raw.mode === "suite" && typeof raw.suiteId !== "string") ||
      (raw.depth !== "full" && raw.depth !== "slim") || !Array.isArray(raw.levels) || raw.levels.some((x) => typeof x !== "string") || !plain(raw.host)) {
    return refuse("request has an unsupported shape");
  }
  if (!Array.isArray(sourceMap.files) || !Array.isArray(sourceMap.edges) || typeof sourceMap.root !== "string" || typeof sourceMap.entry !== "string") return refuse("verified source map is malformed");
  let requestedRepo = "";
  let requestedCorpus = "";
  if (raw.mode === "all") {
    if (typeof raw.repoRoot !== "string" || typeof raw.sourceDir !== "string") return refuse("all mode requires repository and source roots");
    const repoInfo = lstatSync(raw.repoRoot);
    const corpusInfo = lstatSync(raw.corpusDir);
    requestedRepo = realpathSync(raw.repoRoot);
    requestedCorpus = realpathSync(raw.corpusDir);
    if (!repoInfo.isDirectory() || repoInfo.isSymbolicLink() || !corpusInfo.isDirectory() || corpusInfo.isSymbolicLink() ||
        !inside(requestedRepo, requestedCorpus) || !relative(requestedRepo, requestedCorpus).split(sep).join("/").startsWith("code/specs/fixtures/")) return refuse("repository and corpus roots are contained regular directories");
  }
  const corpus = loadV2Corpus(raw.corpusDir, raw.levels as string[]);
  const bindingBytes = Buffer.from(raw.binding, "base64");
  if (bindingBytes.toString("base64") !== raw.binding || bindingBytes.length > 65_536) return refuse("binding encoding is invalid or over the limit");
  const parsed = parseV2Binding(bindingBytes);
  const snapshot = bindingSnapshotForSubject(corpus);
  const host = readV2BindingHost(raw.host);
  const normalized = validateV2Binding(parsed, { types: snapshot.types, ops: snapshot.ops }, host);
  const entryPath = resolve(fileURLToPath(sourceMap.entry));
  const rootPath = resolve(fileURLToPath(sourceMap.root));
  const relativeEntry = entryPath.slice(rootPath.length + (rootPath.endsWith(sep) ? 0 : 1)).split(sep).join("/");
  const sourceRoot = resolve(rootPath, ...normalized.source.split("/"));
  if (entryPath === rootPath || !entryPath.startsWith(rootPath + sep) || relativeEntry !== normalized.import ||
      (sourceRoot !== rootPath && !sourceRoot.startsWith(rootPath + sep)) || !entryPath.startsWith(sourceRoot + sep)) {
    return refuse("binding import is not the verified entry below its declared source root");
  }
  if (normalized.levels.join(",") !== [...raw.levels as string[]].sort().join(",") || normalized.depth !== raw.depth) return refuse("requested levels/depth differ from the validated binding");
  const exports = new Map<string, unknown>();
  for (const row of Object.values(normalized.ops)) {
    const name = (row as Record<string, unknown>)?.["export"];
    if (typeof name !== "string" || !Object.hasOwn(namespace, name)) throw new Error("source-session: bound export is missing");
    exports.set(name, namespace[name]);
  }
  if (raw.mode === "suite") {
    const subject = makeV2Subject(parsed, corpus, host, exports);
    const suite = corpus.suites.find((row) => row.id === raw.suiteId);
    if (suite === undefined) throw new Error("source-session: requested suite is missing");
    const result = runObservedSuite(corpus, suite, subject, raw.depth);
    return { suite: result, source: basename(entryPath), sourceRoot: normalized.source, binding: normalized.module };
  }
  const repoRoot = requestedRepo;
  const corpusDir = requestedCorpus;
  const expectedSource = realpathSync(resolvePath(rootPath, ...normalized.source.split("/")));
  const suppliedSourceInfo = lstatSync(raw.sourceDir as string);
  if (!lstatSync(repoRoot).isDirectory() || !inside(repoRoot, corpusDir) || !inside(repoRoot, expectedSource) ||
      !relative(repoRoot, corpusDir).split(sep).join("/").startsWith("code/specs/fixtures/") ||
      suppliedSourceInfo.isSymbolicLink() || !suppliedSourceInfo.isDirectory() || realpathSync(raw.sourceDir as string) !== expectedSource ||
      (expectedSource !== rootPath && !expectedSource.startsWith(rootPath + sep))) return refuse("repository, corpus, and declared source roots are not contained");
  const mapped = new Map<string, string>();
  for (const file of sourceMap.files) {
    const path = realpathSync(file.url.startsWith("file:") ? fileURLToPath(file.url) : file.url);
    if (!inside(expectedSource, path)) return refuse("every executable imported source is inside the declared source inventory");
    mapped.set(path, file.sha256);
  }
  if (mapped.size === 0 || !mapped.has(entryPath)) return refuse("the bound entry is in the verified source inventory");
  const inventory = new Map(readSourceTree(expectedSource));
  for (const [path, digest] of mapped) {
    const rel = relative(expectedSource, path).split(sep).join("/");
    const bytes = inventory.get(rel);
    if (bytes === undefined || hash(bytes) !== digest) return refuse("a mapped executable differs from the declared source-tree bytes");
  }
  const sourceSha256 = sourceDigest(expectedSource);
  const corpusSnapshot = corpusSourceSnapshot(corpus);
  const casesBytes = readConfinedBytes(join(corpusDir, "cases.tfv"), corpusDir, 64 * 1024 * 1024);
  const specRelative = corpusSnapshot.raw["spec"];
  if (typeof specRelative !== "string" || !specRelative.startsWith("code/specs/") || specRelative.includes("\\") || specRelative.split("/").some((part) => part === "" || part === "." || part === "..")) return refuse("corpus spec path is canonical and repository-relative");
  const specPath = resolve(repoRoot, ...specRelative.split("/"));
  if (!inside(repoRoot, specPath)) return refuse("corpus spec path is repository-contained");
  const specInfo = lstatSync(specPath);
  if (!specInfo.isFile() || specInfo.isSymbolicLink() || !inside(repoRoot, realpathSync(specPath))) return refuse("corpus spec is a contained regular file");
  const specBytes = readConfinedBytes(specPath, repoRoot, 8 * 1024 * 1024);
  const typeTable = readTypeTable(corpusSnapshot.raw["types"]);
  validateExampleTfv(corpusSnapshot.raw, casesBytes, typeTable);
  const subject = makeV2Subject(parsed, corpus, host, exports);
  return runAll(corpus, subject, corpusDir, raw.depth, basename(entryPath), normalized.source, normalized.module,
    repoRoot, expectedSource, sourceSha256, bindingBytes, normalized, host, corpusSnapshot.raw, corpusSnapshot.bytes, casesBytes, specBytes);
}

function runAll(corpus: ReturnType<typeof loadV2Corpus>, subject: V2Subject, corpusDir: string, depth: "full" | "slim", source: string, sourceRoot: string, module: string, repoRoot: string, sourceDir: string, sourceSha256: string, bindingBytes: Uint8Array, binding: ReturnType<typeof validateV2Binding>, host: V2BindingHost, raw: Record<string, unknown>, corpusBytes: Uint8Array, casesBytes: Uint8Array, specBytes: Uint8Array): unknown {
  checkWork(corpus, depth);
  if (hash(readConfinedBytes(join(corpusDir, "corpus.json"), corpusDir, 16 * 1024 * 1024)) !== hash(corpusBytes)) return refuse("corpus.json changed after its checked parse");
  const typeTable = readTypeTable(raw["types"]);
  const opRows = raw["ops"] as Record<string, Record<string, unknown>>;
  const examples: Record<string, unknown>[] = [];
  let exampleCalls = 0;
  for (const item of raw["examples"] as Record<string, unknown>[]) {
    const opName = item["op"] as string;
    const op = readOp(opName, opRows[opName]);
    const args = item["args"];
    if (!Array.isArray(args) || args.length !== op.params.length) return refuse("example arguments differ from its op signature");
    const values = args.map((value, index) => decodeJson(value, op.params[index]!.ty, typeTable));
    const result = subject.call(opName, values);
    exampleCalls += 1;
    const expected = decodeJson(item["expected"], op.ret, typeTable);
    if (Buffer.compare(Buffer.from(streamBytes(result, op.ret)), Buffer.from(streamBytes(expected, op.ret))) !== 0) return refuse(`example ${String(item["id"])} differs from the corpus value`);
    examples.push({ id: item["id"], op: opName, calls: 1, verdict: "pass" });
  }
  const suites: Record<string, unknown>[] = [];
  const observedResults = new Map<string, ReturnType<typeof runObservedSuite>>();
  for (const row of corpus.suites) {
    if (row.suite === undefined) {
      suites.push({ id: row.id, state: "not-live", level: row.level });
      continue;
    }
    const result = runObservedSuite(corpus, row, subject, depth);
    observedResults.set(row.id, result);
    suites.push({ id: row.id, state: "pass", depth, chunks: result.chunks, cases: result.cases, calls: result.observedCalls });
  }
  const controls: Record<string, unknown>[] = [];
  const rawControls = raw["controls"] as Record<string, unknown>[];
  const acceptedBlind = new Set(raw["accepted_blind_faults"] as string[]);
  for (const control of corpus.controls) {
    if (control.state === "not-live") {
      controls.push({ id: control.id, state: "not-live", level: control.level, caught_by: [] });
      continue;
    }
    if (Object.hasOwn(rawControls.find((row) => row["id"] === control.id) ?? {}, "applies_to_forms")) return refuse(`control ${control.id} uses an applicability form not implemented by this lane`);
    if (control.requiredClaims.length === 0) {
      if (!acceptedBlind.has(control.id)) return refuse(`control ${control.id} has no required claims and is not corpus-accepted blind`);
      controls.push({ id: control.id, state: "accepted-blind", caught_by: [] });
      continue;
    }
    const compiled = control.compiled;
    if (compiled === undefined) return refuse(`control ${control.id} has no compiled fault`);
    const faultedSubject: V2Subject = {
      callsTo: (op) => subject.callsTo(op),
      call(op, args) {
        if (op !== compiled.op.name) return subject.call(op, args);
        const changedArgs = compiled.rewriteArgs(args);
        const result = subject.call(op, changedArgs);
        return compiled.rewriteResult(args, result);
      },
    };
    const caught: string[] = [];
    for (const claim of control.requiredClaims) {
      const row = corpus.suites.find((suite) => suite.id === claim);
      if (row === undefined || row.suite === undefined) continue;
      const reachesControlOp = (row.suite.subject?.ops ?? row.suite.body.ops).includes(control.op);
      if (!reachesControlOp) return refuse(`control ${control.id} names a suite that does not dispatch its operation`);
      try { runObservedSuite(corpus, row, faultedSubject, depth); }
      catch (error) {
        if (error instanceof ObservedSemanticMismatch) caught.push(claim);
        else throw error;
      }
    }
    const passed = caught.length > 0;
    if (!passed) return refuse(`control ${control.id} did not catch its required fault`);
    controls.push({ id: control.id, state: passed ? "pass" : "uncaught-fault", op: control.op, fault: control.fault, caught_by: caught });
  }
  const notLive = suites.filter((row) => row["state"] === "not-live").length + controls.filter((row) => row["state"] === "not-live").length;
  const conformanceDir = resolvePath(repoRoot, "code/specs/fixtures/warrant-corpus-conformance-v1");
  const conformance = runConformance(conformanceDir, binding.levels);
  const rawSuites = raw["suites"] as Record<string, unknown>[];
  const testRows: Record<string, unknown>[] = [];
  for (const row of raw["examples"] as Record<string, unknown>[]) {
    testRows.push({ id: row["id"], layer: "portable", kind: "example", op: row["op"], cases: 1, verdict: "pass" });
  }
  for (const record of corpus.suites) {
    const corpusRow = rawSuites.find((row) => row["id"] === record.id);
    if (corpusRow === undefined) return refuse("a loaded suite has no corpus row");
    const ops = corpusRow["ops"] as string[];
    if (record.suite === undefined) {
      testRows.push({ id: record.id, layer: "portable", kind: "exhaustive", claim: corpusRow["claim"], ops, verdict: "not-live", level: record.level });
      continue;
    }
    const observed = observedResults.get(record.id);
    if (observed === undefined) return refuse("a live suite has no completed source-bound execution");
    if (observed.calls !== observed.observedCalls) return refuse("all-call execution is required for this manifest lane");
    const suite = record.suite;
    const isFull = observed.selectedIndices.length === suite.chunks;
    const oracle = (corpusRow["oracle"] as Record<string, unknown>)["kind"] === "reference" ? "reference" : "relational";
    const chunks = observed.chunkRows.map((row) => ({ index: row.index, cases: row.cases, calls: row.calls, inputs_sha256: row.inputsSha256, ...(row.expectedSha256 === undefined ? {} : { expected_sha256: row.expectedSha256 }) }));
    testRows.push({
      id: record.id, layer: "portable", kind: "exhaustive", claim: corpusRow["claim"], ops, depth: isFull ? "full" : "slim",
      product: corpusRow["product"], cases: corpusRow["cases"], discarded: corpusRow["discarded"], calls: observed.observedCalls,
      inputs_sha256: observed.inputsSha256, ...(oracle === "reference" ? { expected_sha256: observed.expectedSha256 } : {}),
      chunks_run: observed.chunkRows.length, chunks_total: suite.chunks, cases_run: observed.cases, chunks, oracle,
      domain_label: corpusRow["domain_label"], binders: corpusRow["binders"], demoted: corpusRow["demoted"],
      unreachable_by_type: 0, unreachable_calls: 0, wraps: corpusRow["wraps"], verdict: "pass",
    });
  }
  const rawControlById = new Map(rawControls.map((row) => [row["id"], row]));
  for (const control of corpus.controls) {
    const row = rawControlById.get(control.id);
    const reported = controls.find((item) => item["id"] === control.id);
    if (row === undefined || reported === undefined) return refuse("a control has no run row");
    const state = reported["state"];
    const applicable = state === "not-live" ? { state: "not-live", level: control.level } : true;
    testRows.push({ id: control.id, layer: "portable", kind: "negctl", fault: control.fault, op: control.op,
      target: row["target_kind"], caught_by: reported["caught_by"], verdict: state === "not-live" ? "not-live" : state === "accepted-blind" ? "accepted-blind" : "pass", applicable });
  }
  const liveOps = new Set<string>();
  for (const row of rawSuites) {
    const required = row["requires"] as string[];
    if (required.every((level) => binding.levels.includes(level))) for (const op of row["ops"] as string[]) liveOps.add(op);
  }
  const rawOps = raw["ops"] as Record<string, Record<string, unknown>>;
  for (const op of liveOps) {
    const sourceOp = rawOps[op];
    if (sourceOp === undefined || ["ensures", "inout", "width_params", "fresh"].some((key) => Object.hasOwn(sourceOp, key))) return refuse(`operation ${op} uses a manifest form not implemented by this lane`);
  }
  const actualDepth = testRows.filter((row) => row["kind"] === "exhaustive" && row["verdict"] !== "not-live").every((row) => row["depth"] === "full") ? "full" : "slim";
  const manifest = buildV2Manifest({ rawCorpus: raw, corpusDir, repoRoot, sourceDir, sourceSha256, corpusBytes, casesBytes, specBytes, bindingBytes, binding, host, tests: testRows, requestedDepth: depth, depth: actualDepth, notLive, conformance: { sha256: conformance.sha256, run: conformance.run } });
  return { source, sourceRoot, module, examples, exampleCalls, suites, controls, notLive, depth: actualDepth, manifest: manifest.manifest, manifestText: manifest.text };
}
