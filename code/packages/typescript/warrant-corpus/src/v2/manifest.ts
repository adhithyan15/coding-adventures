/**
 * Closed v2 lane-manifest construction and validation (VER04r §9.1).
 *
 * The writer receives only results from the source-bound session. It binds
 * those results to the exact corpus, examples, binding, spec, source tree and
 * runner bytes that were read for that session. The checker accepts a manifest
 * only when its canonical bytes equal the independently assembled expected
 * value; this rejects unknown/missing fields and stale or altered rows.
 */
import { createHash } from "node:crypto";
import { lstatSync, realpathSync } from "node:fs";
import { isAbsolute, relative, resolve, sep } from "node:path";
import { frameSources, readSourceTree, runnerDigest, sourceDigest } from "../manifest.ts";
import { CorpusError } from "../errors.ts";
import { parseJson, readConfinedBytes, renderJson } from "../jsonio.ts";
import { parseV2Binding, validateV2Binding, type NormalizedV2Binding, type V2BindingHost } from "./binding.ts";
import { IMPLEMENTED_LEVELS, firstMissingCodePoint } from "./levels.ts";
import { framedDigest, readChunkFile } from "./chunks.ts";
import { chunkFileName, loadV2Corpus, corpusSourceSnapshot } from "./corpus.ts";
import { join } from "node:path";
import { runConformance } from "./conformance.ts";
import { parseType, typeLevels } from "./types.ts";
import type { Param, OpSig } from "./ir.ts";

type Row = Record<string, unknown>;

export interface V2ManifestInput {
  readonly rawCorpus: Row;
  readonly corpusDir: string;
  readonly repoRoot: string;
  readonly sourceDir: string;
  readonly sourceSha256: string;
  readonly corpusBytes: Uint8Array;
  readonly casesBytes: Uint8Array;
  readonly specBytes: Uint8Array;
  readonly bindingBytes: Uint8Array;
  readonly binding: NormalizedV2Binding;
  readonly host: V2BindingHost;
  readonly tests: readonly Row[];
  /** The independently validated operator/binding request, before canonicalization. */
  readonly requestedDepth: "full" | "slim";
  /** Canonical reported depth derived from the selected corpus chunks. */
  readonly depth: "full" | "slim";
  readonly notLive: number;
  readonly conformance: { readonly sha256: string; readonly run: Readonly<Record<string, number>> };
}

function fail(message: string): never {
  throw new CorpusError("manifest", message);
}

function inside(root: string, target: string): boolean {
  const path = relative(root, target);
  return path !== "" && path !== ".." && !path.startsWith(`..${sep}`) && !isAbsolute(path);
}

function sha(bytes: Uint8Array): string {
  return createHash("sha256").update(bytes).digest("hex");
}

function checkedBytes(path: string, root: string, limit: number): Uint8Array {
  const info = lstatSync(path);
  const real = realpathSync(path);
  if (!info.isFile() || info.isSymbolicLink() || !inside(root, real) || info.size > limit) fail("a manifest input is a bounded regular file inside its declared root");
  return readConfinedBytes(real, root, limit);
}

function requireRelative(root: string, rel: unknown, prefix: string, name: string): string {
  if (typeof rel !== "string" || rel.includes("\\") || rel.startsWith("/") || rel.split("/").some((part) => part === "" || part === "." || part === "..") || !rel.startsWith(prefix)) {
    fail(`${name} is not a canonical repository-relative path`);
  }
  const path = resolve(root, ...rel.split("/"));
  if (!inside(root, path)) fail(`${name} is outside the repository`);
  return path;
}

function sortedUniqueRows(rows: readonly Row[]): Row[] {
  const result = [...rows].sort((a, b) => String(a["id"]) < String(b["id"]) ? -1 : String(a["id"]) > String(b["id"]) ? 1 : 0);
  for (let i = 1; i < result.length; i += 1) {
    if (result[i - 1]?.["id"] === result[i]?.["id"]) fail("manifest row IDs are duplicated");
  }
  return result;
}

export function deriveCanonicalDepth(raw: Row, levels: readonly string[], requestedDepth: "full" | "slim"): "full" | "slim" {
  const suites = raw["suites"];
  if (!Array.isArray(suites)) fail("corpus suites are a list");
  const levelSet = new Set(levels);
  const depths = suites.map((candidate) => {
    if (!candidate || typeof candidate !== "object" || Array.isArray(candidate)) fail("suite row is an object");
    const row = candidate as Row;
    const required = row["requires"];
    if (!Array.isArray(required) || required.some((level) => typeof level !== "string")) fail("suite requires is a string list");
    if (!(required as string[]).every((level) => levelSet.has(level))) return undefined;
    const total = row["chunks"];
    const slim = row["slim_chunks"];
    if (!Number.isSafeInteger(total) || !Array.isArray(slim)) fail("live suite has chunk selection metadata");
    const selected = requestedDepth === "full" ? total as number : slim.length;
    return selected === total ? "full" : "slim";
  }).filter((depth): depth is "full" | "slim" => depth !== undefined);
  return depths.every((depth) => depth === "full") ? "full" : "slim";
}

type ReachProgram = ReturnType<typeof loadV2Corpus>["part"]["program"];

function suiteReach(raw: Row, program: ReachProgram): Set<string> {
  const levels = new Set<string>();
  const vars = (raw["binders"] as [string, { type: string }][]).map(([name, spec]) => ({ name, ty: parseType(spec.type, { code: "corpus" }) }));
  for (const variable of vars) {
    const typeSet = new Set<string>();
    typeLevels(variable.ty, typeSet);
    for (const level of typeSet) if (level !== "ir.core") levels.add(level);
  }
  const resultTypes = new Set<string>();
  typeLevels(parseType(raw["result_type"] as string, { code: "corpus" }), resultTypes);
  for (const level of resultTypes) if (level !== "ir.core") levels.add(level);
  const oracle = raw["oracle"] as Row;
  const expressions = [raw["admit"], raw["body"]];
  if (oracle["kind"] === "reference") expressions.push(oracle["expected"], oracle["subject"]);
  for (const expression of expressions) for (const level of program.expressionRequirements(expression, vars)) levels.add(level);
  return levels;
}

function controlReach(fault: Row, op: OpSig, program: ReachProgram): Set<string> {
  const vars: readonly Param[] = fault["kind"] === "pre" ? op.params : [...op.params, { name: "result", ty: op.ret }];
  const expressions = fault["kind"] === "pre" ? (fault["rewrites"] as Row[]).map((row) => row["expr"]) : [fault["expr"]];
  const levels = new Set<string>();
  for (const expression of expressions) {
    for (const level of program.expressionRequirements(expression, vars, [...op.params.map((param) => param.ty), op.ret])) levels.add(level);
  }
  return levels;
}

function requirementsMatch(actual: ReadonlySet<string>, declared: unknown): boolean {
  return Array.isArray(declared) && declared.every((level) => typeof level === "string") &&
    renderJson([...actual].sort()) === renderJson(declared);
}

function faultRequirementsMatch(actual: ReadonlySet<string>, faultRequires: unknown, controlRequires: unknown): boolean {
  if (!Array.isArray(faultRequires) || !Array.isArray(controlRequires) ||
      faultRequires.some((level) => typeof level !== "string") || controlRequires.some((level) => typeof level !== "string")) return false;
  const features = new Set([...actual].filter((level) => level !== "ir.core"));
  const faultFeatures = new Set((faultRequires as string[]).filter((level) => level !== "ir.core"));
  const controlFeatures = new Set((controlRequires as string[]).filter((level) => level !== "ir.core"));
  // Mirror the writer/checker boundary: non-core reach is independently
  // recomputed here; exact core attribution requires §8.2 template attestation.
  return renderJson([...features].sort()) === renderJson([...faultFeatures].sort()) &&
    renderJson([...features].sort()) === renderJson([...controlFeatures].sort()) &&
    faultRequires.includes("ir.core") === controlRequires.includes("ir.core");
}

/** Assemble the exact base-profile manifest from checked run results. */
function assembleV2Manifest(input: V2ManifestInput): { readonly manifest: Row; readonly text: string } {
  const repoRoot = realpathSync(input.repoRoot);
  const corpusDir = realpathSync(input.corpusDir);
  const sourceDir = realpathSync(input.sourceDir);
  if (!lstatSync(repoRoot).isDirectory() || !lstatSync(corpusDir).isDirectory() || !lstatSync(sourceDir).isDirectory()) fail("manifest roots are directories");
  if (!inside(repoRoot, corpusDir) || !inside(repoRoot, sourceDir)) fail("manifest inputs are inside the repository");
  const corpusPath = relative(repoRoot, corpusDir).split(sep).join("/");
  if (!corpusPath.startsWith("code/specs/fixtures/")) fail("corpus path is under code/specs/fixtures");
  const specPath = requireRelative(repoRoot, input.rawCorpus["spec"], "code/specs/", "spec");
  const corpusBytes = input.corpusBytes;
  const casesBytes = input.casesBytes;
  const specBytes = input.specBytes;
  if (sha(checkedBytes(resolve(corpusDir, "corpus.json"), corpusDir, 16 * 1024 * 1024)) !== sha(corpusBytes) ||
      sha(checkedBytes(resolve(corpusDir, "cases.tfv"), corpusDir, 64 * 1024 * 1024)) !== sha(casesBytes) ||
      sha(checkedBytes(specPath, repoRoot, 8 * 1024 * 1024)) !== sha(specBytes)) fail("a corpus, TFV, or spec input changed during the source-bound run");
  const corpusSha256 = sha(corpusBytes);
  const specSha256 = sha(specBytes);
  const parsedCorpus = parseJson(corpusBytes);
  if (renderJson(parsedCorpus) !== renderJson(input.rawCorpus)) fail("the parsed corpus differs from corpus.json bytes");
  if (specSha256 !== input.rawCorpus["spec_sha256"]) fail("spec_sha256 differs from the committed spec bytes");
  const sourceSha256 = input.sourceSha256;
  if (!digestValue(sourceSha256) || sourceDigest(sourceDir) !== sourceSha256) fail("declared source inventory changed during the session");
  const levels = [...input.binding.levels].sort();
  for (let i = 1; i < levels.length; i += 1) if (levels[i - 1] === levels[i]) fail("lane levels are duplicate-free");
  if (renderJson(levels) !== renderJson([...IMPLEMENTED_LEVELS].sort())) fail("manifest levels include every implemented level exactly");
  if (input.requestedDepth !== input.binding.depth) fail("requested depth is the validated binding depth");
  const reportedDepth = deriveCanonicalDepth(input.rawCorpus, input.binding.levels, input.requestedDepth);
  if (input.depth !== reportedDepth) fail("reported depth is derived from requested canonical chunk selection");
  if (!Number.isSafeInteger(input.notLive) || input.notLive < 0) fail("not_live is a non-negative count");
  if (!/^[0-9a-f]{64}$/.test(input.conformance.sha256)) fail("conformance digest is lowercase SHA-256");
  const conformanceRun: Row = Object.create(null) as Row;
  for (const [category, count] of Object.entries(input.conformance.run).sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0)) {
    if (typeof category !== "string" || !Number.isSafeInteger(count) || count <= 0) fail("conformance counts are positive safe integers");
    conformanceRun[category] = count;
  }
  const rows = sortedUniqueRows(input.tests);
  const manifest: Row = {
    schema: "warrant-lane-evidence-v2",
    lane: input.binding.lane,
    package: input.binding.package,
    module: input.binding.module,
    spec: input.rawCorpus["spec"],
    spec_sha256: specSha256,
    corpus: corpusPath,
    corpus_sha256: corpusSha256,
    cases_sha256: sha(casesBytes),
    runner: { name: "warrant-corpus", lane: input.binding.lane, src_sha256: runnerDigest() },
    binding_sha256: sha(input.bindingBytes),
    source_sha256: sourceSha256,
    toolchain: { name: "node", version: process.versions.node },
    evidence_seed: input.binding.seed,
    faulted: false,
    depth: reportedDepth,
    levels,
    not_live: input.notLive,
    conformance_sha256: input.conformance.sha256,
    conformance_run: conformanceRun,
    ops: liveOperationRows(input.rawCorpus, input.binding),
    tests: rows,
  };
  const text = renderJson(manifest);
  return { manifest, text };
}

/** Build and independently validate the exact manifest against immutable inputs. */
export function buildV2Manifest(input: V2ManifestInput): { readonly manifest: Row; readonly text: string } {
  const result = assembleV2Manifest(input);
  validateV2Manifest(new TextEncoder().encode(result.text), input);
  return result;
}

function liveOperationRows(raw: Row, binding: NormalizedV2Binding): Row[] {
  const operations = raw["ops"];
  if (!operations || typeof operations !== "object" || Array.isArray(operations)) fail("corpus ops is an object");
  const normalized = binding.ops as Record<string, Row>;
  const rows: Row[] = [];
  for (const name of Object.keys(operations as Row).sort()) {
    const op = (operations as Row)[name] as Row;
    const required = op["requires"];
    if (!Array.isArray(required) || required.some((level) => typeof level !== "string")) fail("op requires is a string list");
    if (!required.every((level) => binding.levels.includes(level as string))) continue;
    const row = normalized[name];
    if (row === undefined) fail("a live corpus op has no validated binding row");
    // The current subject adapter intentionally supports only the scalar call
    // subset. Do not emit a plausible-looking row for unsupported behavior.
    if (Object.hasOwn(op, "ensures") || Object.hasOwn(op, "inout") || Object.hasOwn(op, "width_params") || Object.hasOwn(op, "fresh")) {
      fail("the validated op uses a subject form not implemented by this lane");
    }
    rows.push({ op: name });
  }
  return rows;
}

/** Strict independent readback for the generated canonical manifest bytes. */
export function validateV2Manifest(bytes: Uint8Array, context: V2ManifestInput): Row {
  let parsed: unknown;
  try { parsed = parseJson(bytes); }
  catch { fail("manifest bytes are not strict JSON"); }
  if (parsed === null || typeof parsed !== "object" || Array.isArray(parsed)) fail("manifest is an object");
  const canonical = renderJson(parsed);
  const decoded = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  if (canonical !== decoded) fail("manifest is not canonically rendered JSON");
  validateClosedShape(parsed as Row);
  const bindingBytes = context.bindingBytes;
  const binding = validateV2Binding(parseV2Binding(bindingBytes), { types: context.rawCorpus["types"], ops: context.rawCorpus["ops"] }, context.host);
  if (renderJson(binding) !== renderJson(context.binding)) fail("validated binding is independently derived from committed binding bytes");
  if (context.requestedDepth !== binding.depth) fail("requested depth matches the validated binding");
  validateCorpusRows(parsed as Row, { ...context, binding });
  const conformance = runConformance(resolve(context.repoRoot, "code/specs/fixtures/warrant-corpus-conformance-v1"), binding.levels);
  if (conformance.sha256 !== context.conformance.sha256 || renderJson(conformance.run) !== renderJson(context.conformance.run)) fail("conformance is independently re-executed from committed fixture inputs");
  const expected = assembleV2Manifest({ ...context, binding, conformance: { sha256: conformance.sha256, run: conformance.run } }).manifest;
  const comparison = JSON.parse(decoded) as Row;
  (comparison["toolchain"] as Row)["version"] = (expected["toolchain"] as Row)["version"];
  if (renderJson(comparison) !== renderJson(expected)) {
    const changed = Object.keys(expected).filter((key) => renderJson(comparison[key]) !== renderJson(expected[key]));
    fail(`manifest differs from the independently assembled session expectation (${changed.join(",")})`);
  }
  return parsed as Row;
}

function record(value: unknown): value is Row { return typeof value === "object" && value !== null && !Array.isArray(value); }
function keys(value: unknown, expected: readonly string[], where: string): Row {
  if (!record(value) || Object.keys(value).length !== expected.length || expected.some((key) => !Object.hasOwn(value, key))) fail(`${where} has a closed key set`);
  return value;
}
function nonnegative(value: unknown): boolean { return Number.isSafeInteger(value) && (value as number) >= 0; }
function digestValue(value: unknown): boolean { return typeof value === "string" && /^[0-9a-f]{64}$/.test(value); }
function oracleIsReference(suite: Row): boolean {
  const oracle = suite["oracle"];
  return record(oracle) && oracle["kind"] === "reference";
}

/** Shape checks are independent of the writer's object and reject equally malformed expected/output values. */
function validateClosedShape(manifest: Row): void {
  keys(manifest, ["schema", "lane", "package", "module", "spec", "spec_sha256", "corpus", "corpus_sha256", "cases_sha256", "runner", "binding_sha256", "source_sha256", "toolchain", "evidence_seed", "faulted", "depth", "levels", "not_live", "conformance_sha256", "conformance_run", "ops", "tests"], "manifest");
  if (manifest["schema"] !== "warrant-lane-evidence-v2" || manifest["faulted"] !== false || (manifest["depth"] !== "full" && manifest["depth"] !== "slim") || !nonnegative(manifest["not_live"])) fail("manifest base values are valid");
  for (const name of ["lane", "package", "module", "spec", "corpus", "evidence_seed"]) if (typeof manifest[name] !== "string") fail(`manifest ${name} is text`);
  for (const name of ["spec_sha256", "corpus_sha256", "cases_sha256", "binding_sha256", "source_sha256", "conformance_sha256"]) if (!digestValue(manifest[name])) fail(`manifest ${name} is lowercase SHA-256`);
  const runner = keys(manifest["runner"], ["name", "lane", "src_sha256"], "runner");
  if (runner["name"] !== "warrant-corpus" || typeof runner["lane"] !== "string" || !digestValue(runner["src_sha256"])) fail("runner fields are valid");
  const toolchain = keys(manifest["toolchain"], ["name", "version"], "toolchain");
  if (toolchain["name"] !== "node" || typeof toolchain["version"] !== "string") fail("toolchain fields are valid");
  if (!Array.isArray(manifest["levels"]) || (manifest["levels"] as unknown[]).some((level) => typeof level !== "string")) fail("levels is a string list");
  const conformanceRun = manifest["conformance_run"];
  if (!record(conformanceRun) || Object.values(conformanceRun).some((count) => !Number.isSafeInteger(count) || (count as number) <= 0)) fail("conformance_run contains positive integer counts");
  if (!Array.isArray(manifest["ops"])) fail("ops is an array");
  let previousOp = "";
  for (const row of manifest["ops"] as unknown[]) {
    const op = keys(row, ["op"], "operation row");
    if (typeof op["op"] !== "string" || (previousOp !== "" && previousOp >= op["op"])) fail("operation names are sorted and unique");
    previousOp = op["op"] as string;
  }
  if (!Array.isArray(manifest["tests"])) fail("tests is an array");
  let previous = "";
  const seen = new Set<string>();
  for (const item of manifest["tests"] as unknown[]) {
    if (!record(item) || typeof item["id"] !== "string" || seen.has(item["id"]) || (previous !== "" && previous >= item["id"])) fail("test rows have unique code-point-sorted IDs");
    const row = item as Row;
    seen.add(row["id"] as string); previous = row["id"] as string;
    if (row["kind"] === "example") {
      keys(row, ["id", "layer", "kind", "op", "cases", "verdict"], "example row");
      if (row["layer"] !== "portable" || typeof row["op"] !== "string" || row["cases"] !== 1 || row["verdict"] !== "pass") fail("example row values are valid");
    } else if (row["kind"] === "exhaustive" && row["verdict"] === "not-live") {
      keys(row, ["id", "layer", "kind", "claim", "ops", "verdict", "level"], "not-live suite row");
      if (row["layer"] !== "portable" || typeof row["claim"] !== "string" || !Array.isArray(row["ops"]) || typeof row["level"] !== "string") fail("not-live row values are valid");
    } else if (row["kind"] === "exhaustive") {
      const liveKeys = ["id", "layer", "kind", "claim", "ops", "depth", "product", "cases", "discarded", "calls", "inputs_sha256", "chunks_run", "chunks_total", "cases_run", "chunks", "oracle", "domain_label", "binders", "demoted", "unreachable_by_type", "unreachable_calls", "wraps", "verdict"];
      if (row["oracle"] === "reference") liveKeys.push("expected_sha256");
      keys(row, liveKeys, "live suite row");
      if (row["layer"] !== "portable" || row["verdict"] !== "pass" || typeof row["claim"] !== "string" || typeof row["domain_label"] !== "string" ||
          !["full", "slim"].includes(row["depth"] as string) || !["reference", "relational"].includes(row["oracle"] as string) ||
          !Array.isArray(row["ops"]) || (row["ops"] as unknown[]).some((op) => typeof op !== "string") || !Array.isArray(row["chunks"]) ||
          !Array.isArray(row["binders"]) || !Array.isArray(row["demoted"]) || (row["demoted"] as unknown[]).some((path) => typeof path !== "string")) fail("live suite row values are valid");
      for (const name of ["product", "cases", "discarded", "calls", "chunks_run", "chunks_total", "cases_run", "unreachable_by_type", "unreachable_calls", "wraps"]) if (!nonnegative(row[name])) fail(`suite ${name} is a non-negative integer`);
      if (!digestValue(row["inputs_sha256"]) || (row["oracle"] === "reference" && !digestValue(row["expected_sha256"]))) fail("suite digests are valid");
      for (const chunk of row["chunks"] as unknown[]) {
        const chunkKeys = ["index", "cases", "calls", "inputs_sha256"];
        if (row["oracle"] === "reference") chunkKeys.push("expected_sha256");
        const c = keys(chunk, chunkKeys, "chunk row");
        for (const name of ["index", "cases", "calls"]) if (!nonnegative(c[name])) fail(`chunk ${name} is a non-negative integer`);
        if (!digestValue(c["inputs_sha256"]) || (row["oracle"] === "reference" && !digestValue(c["expected_sha256"]))) fail("chunk digests are valid");
      }
    } else if (row["kind"] === "negctl") {
      keys(row, ["id", "layer", "kind", "fault", "op", "target", "caught_by", "verdict", "applicable"], "control row");
      if (row["layer"] !== "portable" || typeof row["fault"] !== "string" || typeof row["op"] !== "string" || typeof row["target"] !== "string" ||
          !Array.isArray(row["caught_by"]) || (row["caught_by"] as unknown[]).some((id) => typeof id !== "string")) fail("control row values are valid");
      const applicable = row["applicable"];
      if (applicable !== true && record(applicable)) {
        if (applicable["state"] === "not-live") { keys(applicable, ["state", "level"], "not-live applicability"); if (typeof applicable["level"] !== "string") fail("not-live level is text"); }
        else if (applicable["state"] === "not-applicable") { keys(applicable, ["state", "form"], "not-applicable applicability"); if (typeof applicable["form"] !== "string") fail("not-applicable form is text"); }
        else fail("control applicability is a closed union");
      } else if (applicable !== true) fail("control applicability is a closed union");
      if (!["pass", "accepted-blind", "not-applicable", "not-live"].includes(row["verdict"] as string)) fail("control verdict is valid");
    } else fail("test row kind is known");
  }
}

function validateCorpusRows(manifest: Row, context: V2ManifestInput): void {
  const raw = context.rawCorpus;
  const loadedCorpus = loadV2Corpus(context.corpusDir, context.binding.levels);
  const loadedSnapshot = corpusSourceSnapshot(loadedCorpus);
  if (sha(loadedSnapshot.bytes) !== sha(context.corpusBytes) || renderJson(loadedSnapshot.raw) !== renderJson(raw)) fail("checker corpus snapshot matches the parsed and hashed input");
  const rows = manifest["tests"] as Row[];
  if (manifest["module"] !== raw["module"] || manifest["spec"] !== raw["spec"] || manifest["lane"] !== context.binding.lane ||
      manifest["package"] !== context.binding.package || manifest["evidence_seed"] !== context.binding.seed) fail("manifest identity matches the corpus and validated binding");
  const expectedIds = [
    ...((raw["examples"] as Row[]).map((row) => row["id"])),
    ...((raw["suites"] as Row[]).map((row) => row["id"])),
    ...((raw["controls"] as Row[]).map((row) => row["id"])),
  ].sort();
  if (renderJson(rows.map((row) => row["id"])) !== renderJson(expectedIds)) fail("manifest test identities exactly cover the corpus");
  const suites = new Map((raw["suites"] as Row[]).map((row) => [row["id"], row]));
  const corpusOps = raw["ops"] as Record<string, Row>;
  const expectedOps = Object.keys(corpusOps).filter((name) => {
    const requires = corpusOps[name]?.["requires"];
    return Array.isArray(requires) && requires.every((level) => context.binding.levels.includes(level as string));
  }).sort();
  if (renderJson((manifest["ops"] as Row[]).map((row) => row["op"])) !== renderJson(expectedOps)) fail("operation rows are independently selected from corpus requirements");
  const controls = new Map((raw["controls"] as Row[]).map((row) => [row["id"], row]));
  const faults = new Map(((raw["faults"] as Row[]) ?? []).map((row) => [row["fault"] && row["op"] ? `warrant/${raw["module"]}/negctl/exhaustive/${String(row["op"])}/${String(row["fault"])}` : "", row]));
  const examples = new Map((raw["examples"] as Row[]).map((row) => [row["id"], row]));
  const acceptedBlind = new Set(raw["accepted_blind_faults"] as string[]);
  let notLive = 0;
  for (const row of rows) {
    if (row["kind"] === "example") {
      const source = examples.get(row["id"]);
      if (source === undefined || row["op"] !== source["op"] || row["cases"] !== 1 || row["verdict"] !== "pass") fail("example rows match checked corpus examples");
      continue;
    }
    if (row["kind"] === "exhaustive") {
      const source = suites.get(row["id"]);
      if (source === undefined || row["claim"] !== source["claim"] || renderJson(row["ops"]) !== renderJson(source["ops"])) fail("suite identity and operations are copied from the corpus");
      const loadedRecord = loadedCorpus.suites.find((candidate) => candidate.id === row["id"]);
      if (loadedRecord === undefined) fail("checker corpus has every suite");
      const actualReach = suiteReach(source, loadedCorpus.part.program);
      if (!requirementsMatch(actualReach, source["requires"])) fail("suite requires exactly match independently recomputed R9 reach");
      const missing = firstMissingCodePoint(actualReach, new Set(context.binding.levels));
      if (row["verdict"] === "not-live") {
        notLive += 1;
        if (loadedRecord.suite !== undefined || missing === undefined || row["level"] !== missing || loadedRecord.level !== missing) fail("not-live suite uses the first code-point-ordered missing level in full expression reach");
        continue;
      }
      if (loadedRecord.suite === undefined || missing !== undefined) fail("a suite requiring a missing level cannot be live");
      const total = source["chunks"] as number;
    const selection = context.requestedDepth === "full" ? Array.from({ length: total }, (_, index) => index) : source["slim_chunks"] as number[];
      const chunks = row["chunks"] as Row[];
      const committedChunks = readChunkFile(readConfinedBytes(join(context.corpusDir, "chunks", chunkFileName(loadedRecord.suite.claim)), context.corpusDir, 2 * 1024 * 1024), loadedRecord.suite);
      const selectedCommitted = selection.map((index) => committedChunks[index]);
      if (selectedCommitted.some((chunk) => chunk === undefined)) fail("selected corpus chunk exists");
      const expectedChunks = selectedCommitted.map((chunk, at) => ({ index: selection[at], cases: chunk!.cases, calls: chunk!.calls, inputs_sha256: chunk!.inputs, ...(oracleIsReference(source) ? { expected_sha256: chunk!.expected } : {}) }));
      if (renderJson(chunks) !== renderJson(expectedChunks)) fail("chunk rows match the corpus-selected chunk file commitments");
      const actuallyFull = selection.length === total;
      if (row["depth"] !== (actuallyFull ? "full" : "slim") || row["chunks_total"] !== total || row["chunks_run"] !== selection.length ||
          renderJson(chunks.map((chunk) => chunk["index"])) !== renderJson(selection)) fail("suite chunk selection is independently derived from the corpus");
      if (row["product"] !== source["product"] || row["cases"] !== source["cases"] || row["discarded"] !== source["discarded"] || row["wraps"] !== source["wraps"] ||
          row["domain_label"] !== source["domain_label"] || renderJson(row["binders"]) !== renderJson(source["binders"]) || renderJson(row["demoted"]) !== renderJson(source["demoted"])) fail("suite corpus metadata is exact");
      if ((row["calls"] as number) + (row["unreachable_calls"] as number) !== chunks.reduce((sum, chunk) => sum + (chunk["calls"] as number), 0) ||
          row["cases_run"] !== chunks.reduce((sum, chunk) => sum + (chunk["cases"] as number), 0)) fail("suite counts reconcile with selected chunks");
      const oracle = oracleIsReference(source) ? "reference" : "relational";
      if (row["oracle"] !== oracle) fail("suite oracle is derived from the corpus");
      const inputDigest = framedDigest(chunks.map((chunk) => chunk["inputs_sha256"] as string));
      const expectedDigest = oracle === "reference" ? framedDigest(chunks.map((chunk) => chunk["expected_sha256"] as string)) : undefined;
      if (row["inputs_sha256"] !== inputDigest || (oracle === "reference" && row["expected_sha256"] !== expectedDigest)) fail("suite aggregate digests match the selected chunk commitments");
      const sourceInputs = actuallyFull ? source["inputs_sha256"] : source["slim_inputs_sha256"];
      const sourceExpected = actuallyFull ? source["expected_sha256"] : source["slim_expected_sha256"];
      if (inputDigest !== sourceInputs || (oracle === "reference" && expectedDigest !== sourceExpected)) fail("suite aggregate digest matches corpus selection");
      if (row["calls"] !== chunks.reduce((sum, chunk) => sum + (chunk["calls"] as number), 0) || row["unreachable_calls"] !== 0 || row["unreachable_by_type"] !== 0) fail("this scalar source adapter claims only fully reachable calls");
      continue;
    }
    if (row["kind"] === "negctl") {
      const rowId = row["id"];
      if (typeof rowId !== "string") fail("control row ID is text");
      const source = controls.get(rowId);
      if (source === undefined || row["fault"] !== source["fault"] || row["op"] !== source["op"] || row["target"] !== source["target_kind"]) fail("control identity is copied from the corpus");
      const loadedControl = loadedCorpus.controls.find((candidate) => candidate.id === row["id"]);
      if (loadedControl === undefined) fail("checker corpus has every control");
      const fault = faults.get(rowId);
      const op = loadedCorpus.part.program.ops.get(String(source["op"]));
      if (!fault || !op) fail("control reaches a validated fault and operation");
      const actualReach = controlReach(fault, op, loadedCorpus.part.program);
      if (!faultRequirementsMatch(actualReach, fault["requires"], source["requires"])) fail("fault and control feature requires match independently recomputed R9 reach");
      const statusReach = new Set([...actualReach].filter((level) => level !== "ir.core"));
      if ((fault["requires"] as string[]).includes("ir.core")) statusReach.add("ir.core");
      const missing = firstMissingCodePoint(statusReach, new Set(context.binding.levels));
      if ((loadedControl.state === "not-live") !== (missing !== undefined) || (missing !== undefined && loadedControl.level !== missing)) fail("control state independently matches its complete transitive expression reach");
      if (missing !== undefined) {
        const app = row["applicable"] as Row;
        if (row["verdict"] !== "not-live" || app["state"] !== "not-live" || (row["caught_by"] as string[]).length !== 0) fail("deferred control reports the first missing level and no semantic witness");
        if (app["level"] !== missing || loadedControl.level !== missing) fail("deferred control uses the first code-point-ordered missing level");
        notLive += 1;
        continue;
      }
      if (Object.hasOwn(source, "applies_to_forms")) fail("form-dependent controls are outside this scalar base profile");
      const required = source["required_claims"] as string[];
      const caught = row["caught_by"] as string[];
      if (new Set(caught).size !== caught.length || caught.some((id) => !required.includes(id))) fail("caught_by is an ordered duplicate-free subset of required claims");
      const positions = caught.map((id) => required.indexOf(id));
      if (positions.some((position, index) => index > 0 && position <= (positions[index - 1] as number))) fail("caught_by preserves required_claims order");
      for (const id of caught) {
        const target = rows.find((candidate) => candidate["id"] === id);
        if (target === undefined || target["kind"] !== "exhaustive" || target["verdict"] === "not-live" || !(target["ops"] as string[]).includes(row["op"] as string)) fail("caught_by claims are live and dispatch the control operation");
      }
      if (row["verdict"] === "pass" && caught.length === 0) fail("a passing control has a semantic witness");
      if (row["verdict"] === "accepted-blind" && (required.length !== 0 || !acceptedBlind.has(rowId))) fail("accepted-blind is corpus-authorized");
      if (row["verdict"] === "not-live") {
        fail("a live control cannot be reported not-live");
      } else if (row["applicable"] !== true || row["verdict"] === "not-applicable") fail("live controls are applicable and unsupported forms fail closed");
      continue;
    }
  }
  const selectedDepth = deriveCanonicalDepth(raw, context.binding.levels, context.requestedDepth);
  if (context.depth !== selectedDepth || manifest["not_live"] !== notLive || manifest["not_live"] !== context.notLive || manifest["depth"] !== selectedDepth || renderJson(manifest["levels"]) !== renderJson([...context.binding.levels].sort())) fail("lane state matches independently selected validated session inputs");
}
