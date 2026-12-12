/**
 * # Source map preparation and pinned Node child launch
 *
 * The parent process verifies the complete Warrant `src` tree and each file
 * in the closed import map before Node starts. The tracked loader verifies the
 * exact bytes again as Node loads them, closing the preflight/evaluation gap.
 */
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { lstatSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, posix, relative, resolve, sep } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath, pathToFileURL } from "node:url";
import { types as utilTypes } from "node:util";
import { frameSources, readSourceTree, sourceDigest } from "../manifest.ts";
import { SOURCE_BOOTSTRAP_SOURCE, SOURCE_LOADER_SOURCE } from "./source-runtime.ts";
import { parseV2Binding, validateV2Binding } from "./binding.ts";
import { bindingSnapshotForSubject, corpusSourceSnapshot, loadV2Corpus } from "./corpus.ts";
import { IMPLEMENTED_LEVELS } from "./levels.ts";
import { readConfinedBytes } from "../jsonio.ts";

const NODE_VERSION = "22.23.5";
const NODE_SHA256 = "2f822d544601dfff107f57d945b649d15c5bf6302595735a6bd9cdc7ee9669bd";
const MAX_FILES = 128;
const MAX_EDGES = 256;
const MAX_CONFIG_BYTES = 65_536;
const MAX_REQUEST_BYTES = 65_536;
export const MAX_WORKER_MS = 15 * 60 * 1000;
const HEX = /^[0-9a-f]{64}$/;

export interface SourceEdgeInput {
  readonly parent: string;
  readonly specifier: string;
  readonly target: string;
}

export interface SourceMapInput {
  readonly sourceRoot: string;
  readonly entry: string;
  readonly files: readonly string[];
  readonly edges: readonly SourceEdgeInput[];
}

interface SourceMapFile { readonly url: string; readonly sha256: string }
interface SourceMapEdge { readonly parent: string; readonly specifier: string; readonly target: string }
export interface PreparedSourceMap {
  readonly rootPath: string;
  readonly rootUrl: string;
  readonly entryUrl: string;
  readonly fullSourceSha256: string;
  readonly loaderSha256: string;
  readonly bootstrapSha256: string;
  readonly config: {
    readonly bootstrap: string;
    readonly root: string;
    readonly entry: string;
    readonly files: readonly SourceMapFile[];
    readonly edges: readonly SourceMapEdge[];
  };
}

interface SourceMapAuthority {
  readonly runtimeDir: string;
  readonly rootPath: string;
  readonly fullSourceSha256: string;
  readonly loaderSha256: string;
  readonly bootstrapSha256: string;
  readonly configJson: string;
}
const sourceMapAuthorities = new WeakMap<object, SourceMapAuthority>();

function fail(message: string): never { throw new Error(`source-map: ${message}`); }
function digest(bytes: Uint8Array): string { return createHash("sha256").update(bytes).digest("hex"); }

function preflightAllSession(authority: SourceMapAuthority, request: Readonly<Record<string, unknown>>): void {
  if (request["mode"] !== "all") return;
  const repoName = request["repoRoot"];
  const corpusName = request["corpusDir"];
  const sourceName = request["sourceDir"];
  const bindingText = request["binding"];
  const levels = request["levels"];
  const host = request["host"];
  if ([repoName, corpusName, sourceName, bindingText].some((value) => typeof value !== "string") || !Array.isArray(levels) || levels.some((level) => typeof level !== "string")) fail("all-session roots, binding and levels are present");
  const repoInfo = lstatSync(repoName as string);
  const corpusInfo = lstatSync(corpusName as string);
  if (!repoInfo.isDirectory() || repoInfo.isSymbolicLink() || !corpusInfo.isDirectory() || corpusInfo.isSymbolicLink()) fail("all-session roots are regular directories");
  const repoRoot = realpathSync(repoName as string);
  const corpusDir = realpathSync(corpusName as string);
  if (!isInside(repoRoot, corpusDir) || !relative(repoRoot, corpusDir).split(sep).join("/").startsWith("code/specs/fixtures/")) fail("corpus root is confined to repository fixtures");
  const corpus = loadV2Corpus(corpusDir, levels as string[]);
  const state = bindingSnapshotForSubject(corpus);
  const bytes = Buffer.from(bindingText as string, "base64");
  if (bytes.toString("base64") !== bindingText) fail("binding is canonical base64");
  const parsed = parseV2Binding(bytes);
  const binding = validateV2Binding(parsed, { types: state.types, ops: state.ops }, host);
  if (binding.levels.length !== IMPLEMENTED_LEVELS.length || IMPLEMENTED_LEVELS.some((level) => !binding.levels.includes(level)) ||
      renderLevels(levels as string[]) !== renderLevels(binding.levels)) fail("manifest lane declares every implemented level exactly");
  const config = JSON.parse(authority.configJson) as { root: string; entry: string; files: { url: string; sha256: string }[] };
  const rootPath = realpathSync(fileURLToPath(config.root));
  const sourceRoot = realpathSync(resolve(rootPath, ...binding.source.split("/")));
  const sourceInfo = lstatSync(sourceName as string);
  if (sourceInfo.isSymbolicLink() || !sourceInfo.isDirectory() || realpathSync(sourceName as string) !== sourceRoot ||
      !isInside(rootPath, sourceRoot) || !isInside(repoRoot, sourceRoot)) fail("declared source root is confined and matches binding");
  const entry = realpathSync(fileURLToPath(config.entry));
  const entryRelative = relative(rootPath, entry).split(sep).join("/");
  if (entryRelative !== binding.import || !isInside(sourceRoot, entry)) fail("entry is within the binding's source subtree");
  const inventory = new Map(readSourceTree(sourceRoot));
  for (const file of config.files) {
    const path = realpathSync(fileURLToPath(file.url));
    const rel = relative(sourceRoot, path);
    const source = inventory.get(rel.split(sep).join("/"));
    if (!isInside(sourceRoot, path) || source === undefined || digest(source) !== file.sha256) fail("every executable import is hash-bound inside the declared source subtree");
  }
  const raw = corpusSourceSnapshot(corpus).raw;
  const spec = raw["spec"];
  if (typeof spec !== "string" || !spec.startsWith("code/specs/") || spec.includes("\\") || spec.split("/").some((part) => part === "" || part === "." || part === "..")) fail("spec path is canonical");
  const specPath = resolve(repoRoot, ...spec.split("/"));
  if (!isInside(repoRoot, specPath)) fail("spec path is repository-confined");
  const specInfo = lstatSync(specPath);
  if (!specInfo.isFile() || specInfo.isSymbolicLink() || !isInside(repoRoot, realpathSync(specPath))) fail("spec is a contained regular file");
  const specBytes = readConfinedBytes(specPath, repoRoot, 8 * 1024 * 1024);
  if (digest(specBytes) !== raw["spec_sha256"]) fail("spec bytes match the corpus commitment");
  readConfinedBytes(join(corpusDir, "cases.tfv"), corpusDir, 64 * 1024 * 1024);
}

function isInside(root: string, path: string): boolean { const rel = relative(root, path); return rel !== "" && rel !== ".." && !rel.startsWith(`..${sep}`) && !rel.startsWith(sep); }
function renderLevels(levels: readonly string[]): string { return [...levels].sort().join(","); }

/** Validate paths, hash every mapped byte, and return the exact loader config. */
export function prepareSourceMap(input: SourceMapInput): PreparedSourceMap {
  if (input === null || typeof input !== "object" || utilTypes.isProxy(input) ||
      Object.getPrototypeOf(input) !== Object.prototype ||
      Object.keys(input).length !== 4 || !["sourceRoot", "entry", "files", "edges"].every((key) => Object.hasOwn(input, key)) ||
      typeof input.sourceRoot !== "string" || typeof input.entry !== "string" ||
      !Array.isArray(input.files) || !Array.isArray(input.edges)) fail("input is malformed");
  if (input.files.length < 1 || input.files.length > MAX_FILES || input.edges.length > MAX_EDGES) fail("file or edge count is outside the bound");
  const root = realpathSync(input.sourceRoot);
  if (!lstatSync(root).isDirectory()) fail("source root is not a directory");
  const rootUrl = `${pathToFileURL(root).href}/`;
  // `readSourceTree` is the exact existing warrant-src-v1 inventory. It checks
  // symlinks, skipped directories, depth and file size before reading bytes.
  const inventory = readSourceTree(root);
  const inventoryByName = new Map(inventory);
  const filesByName = new Map<string, string>();
  for (const name of input.files) {
    if (typeof name !== "string" || name.length > 512 || !name.endsWith(".ts")) fail("only bounded verified TypeScript source paths are supported");
    if (filesByName.has(name)) fail("duplicate source path");
    const bytes = inventoryByName.get(name);
    if (bytes === undefined) fail("mapped file is absent from the exact production source inventory");
    const path = resolve(root, ...name.split("/"));
    const rel = relative(root, path);
    if (rel === "" || rel === ".." || rel.startsWith(`..${sep}`)) fail("source path is outside the checked inventory root");
    filesByName.set(name, path);
  }
  const entryPath = filesByName.get(input.entry);
  if (entryPath === undefined) fail("entry is absent from the file table");
  const files: SourceMapFile[] = [...filesByName].map(([name, path]) => ({
    url: pathToFileURL(path).href,
    sha256: digest(inventoryByName.get(name) as Uint8Array),
  }));
  const edges: SourceMapEdge[] = [];
  const edgeKeys = new Set<string>();
  for (const edge of input.edges) {
    if (edge === null || typeof edge !== "object" || utilTypes.isProxy(edge) || Object.getPrototypeOf(edge) !== Object.prototype ||
        Object.keys(edge).length !== 3 || !["parent", "specifier", "target"].every((key) => Object.hasOwn(edge, key)) ||
        typeof edge.parent !== "string" || edge.parent.length > 512 ||
        typeof edge.target !== "string" || edge.target.length > 512 ||
        typeof edge.specifier !== "string" || edge.specifier.length === 0 || edge.specifier.length > 256) fail("edge row is malformed");
    const parentPath = filesByName.get(edge.parent);
    if (parentPath === undefined) fail("edge parent is not a mapped file");
    const parent = pathToFileURL(parentPath).href;
    let target: string;
    if (edge.target.startsWith("node:")) {
      if (edge.target !== "node:util" || edge.specifier !== edge.target) fail("only the measured node:util builtin edge is supported");
      target = edge.target;
    } else {
      const targetPath = filesByName.get(edge.target);
      if (targetPath === undefined) fail("edge target is not a mapped file");
      if (!edge.specifier.startsWith("./") && !edge.specifier.startsWith("../")) fail("source edges must be relative specifiers");
      if (!edge.specifier.endsWith(".js") || edge.specifier.includes("\\")) fail("source edges must use the reviewed .js-to-.ts form");
      const expectedTarget = posix.normalize(posix.join(posix.dirname(edge.parent), edge.specifier.replace(/\.js$/, ".ts")));
      if (expectedTarget !== edge.target) fail("edge target is not the sibling .ts for its .js specifier");
      target = pathToFileURL(targetPath).href;
    }
    const key = `${parent}|${edge.specifier}`;
    if (edgeKeys.has(key)) fail("duplicate import edge");
    edgeKeys.add(key);
    edges.push({ parent, specifier: edge.specifier, target });
  }
  const fullSourceSha256 = digest(frameSources(inventory));
  if (!HEX.test(fullSourceSha256)) fail("source tree digest is malformed");
  const runtimeDir = mkdtempSync(join(tmpdir(), "warrant-v2-runtime-"));
  try {
    const loaderPath = join(runtimeDir, "loader.mjs");
    const bootstrapPath = join(runtimeDir, "bootstrap.mjs");
    writeFileSync(loaderPath, SOURCE_LOADER_SOURCE, { flag: "wx", mode: 0o600 });
    writeFileSync(bootstrapPath, SOURCE_BOOTSTRAP_SOURCE, { flag: "wx", mode: 0o600 });
    const loaderBytes = readFileSync(loaderPath);
    const bootstrapBytes = readFileSync(bootstrapPath);
    const loaderSha256 = digest(loaderBytes);
    const bootstrapSha256 = digest(bootstrapBytes);
    if (loaderSha256 !== digest(Buffer.from(SOURCE_LOADER_SOURCE, "utf8")) || bootstrapSha256 !== digest(Buffer.from(SOURCE_BOOTSTRAP_SOURCE, "utf8"))) {
      fail("emitted loader/bootstrap bytes differ from their hashed TypeScript source literals");
    }
    const config = { bootstrap: pathToFileURL(bootstrapPath).href, root: rootUrl, entry: pathToFileURL(entryPath).href, files, edges };
    if (Buffer.byteLength(JSON.stringify(config), "utf8") > MAX_CONFIG_BYTES) fail("serialized source map exceeds the limit");
    const configJson = JSON.stringify(config);
    const prepared: PreparedSourceMap = { rootPath: root, rootUrl, entryUrl: config.entry, fullSourceSha256, loaderSha256, bootstrapSha256, config };
    sourceMapAuthorities.set(prepared, Object.freeze({
      runtimeDir,
      rootPath: root,
      fullSourceSha256,
      loaderSha256,
      bootstrapSha256,
      configJson,
    }));
    return prepared;
  } catch (error) {
    rmSync(runtimeDir, { recursive: true, force: true });
    throw error;
  }
}

/** Remove the one-time generated executable files after an unused or completed map. */
export function releaseSourceMap(map: PreparedSourceMap): void {
  const authority = sourceMapAuthorities.get(map);
  if (authority === undefined) return;
  sourceMapAuthorities.delete(map);
  rmSync(authority.runtimeDir, { recursive: true, force: true });
}

/** Serialize plain JSON data without allocating an unbounded stringify result. */
export function encodeSessionRequest(input: unknown): string {
  if (input === null || typeof input !== "object" || Array.isArray(input) || utilTypes.isProxy(input)) fail("worker request must be a plain JSON object");
  const pieces: string[] = [];
  const active = new Set<object>();
  let bytes = 0;
  let nodes = 0;
  const append = (text: string): void => {
    bytes += Buffer.byteLength(text, "utf8");
    if (bytes > MAX_REQUEST_BYTES) fail("worker request exceeds the size bound");
    pieces.push(text);
  };
  const visit = (value: unknown, depth: number): void => {
    nodes += 1;
    if (nodes > 8_192 || depth > 32) fail("worker request exceeds its structure bound");
    if (value === null) { append("null"); return; }
    if (typeof value === "boolean") { append(value ? "true" : "false"); return; }
    if (typeof value === "number") {
      if (!Number.isFinite(value)) fail("worker request contains a non-finite number");
      append(JSON.stringify(value) as string);
      return;
    }
    if (typeof value === "string") {
      if (value.length > MAX_REQUEST_BYTES) fail("worker request string exceeds the size bound");
      append(JSON.stringify(value));
      return;
    }
    if (typeof value !== "object") fail("worker request is not JSON data");
    if (utilTypes.isProxy(value) || active.has(value)) fail("worker request contains a proxy or cycle");
    active.add(value);
    try {
      if (Array.isArray(value)) {
        if (Object.getPrototypeOf(value) !== Array.prototype || value.length > 8_192) fail("worker request array is not plain bounded data");
        const keys = Reflect.ownKeys(value);
        if (keys.length !== value.length + 1 || keys.some((key) => typeof key !== "string" || (key !== "length" && !/^(0|[1-9][0-9]*)$/.test(key)))) {
          fail("worker request array is sparse or has extra properties");
        }
        const descriptors = Object.getOwnPropertyDescriptors(value) as Record<string, PropertyDescriptor>;
        append("[");
        for (let index = 0; index < value.length; index += 1) {
          if (index > 0) append(",");
          const descriptor = descriptors[String(index)];
          if (descriptor === undefined || !Object.hasOwn(descriptor, "value")) fail("worker request array contains an accessor");
          visit(descriptor.value, depth + 1);
        }
        append("]");
        return;
      }
      const proto = Object.getPrototypeOf(value);
      if (proto !== Object.prototype && proto !== null) fail("worker request contains a non-plain object");
      const keys = Reflect.ownKeys(value);
      if (keys.length > 4_096 || keys.some((key) => typeof key !== "string")) fail("worker request object has too many or non-text keys");
      const descriptors = Object.getOwnPropertyDescriptors(value) as Record<string, PropertyDescriptor>;
      const ordered = (keys as string[]).sort();
      append("{");
      for (let index = 0; index < ordered.length; index += 1) {
        const key = ordered[index] as string;
        if (key.length > MAX_REQUEST_BYTES) fail("worker request property name exceeds the size bound");
        const descriptor = descriptors[key];
        if (descriptor === undefined || !Object.hasOwn(descriptor, "value")) fail("worker request contains an accessor");
        if (index > 0) append(",");
        append(JSON.stringify(key));
        append(":");
        visit(descriptor.value, depth + 1);
      }
      append("}");
    } finally {
      active.delete(value);
    }
  };
  visit(input, 0);
  return pieces.join("");
}

export interface SourceWorkerResult {
  readonly status: number | null;
  readonly signal: NodeJS.Signals | null;
  readonly stdout: string;
  readonly stderr: string;
}

/** Run the measured, ordered Node flags with the tracked loader/bootstrap. */
export function runSourceWorker(map: PreparedSourceMap, request: Readonly<Record<string, unknown>>, timeoutMs = MAX_WORKER_MS): SourceWorkerResult {
  const authority = sourceMapAuthorities.get(map);
  if (authority === undefined) fail("source map runtime directory is unknown or was already released");
  try {
    if (process.versions.node !== NODE_VERSION || process.platform !== "linux" || process.arch !== "x64") fail("runtime differs from the reviewed feasibility probe");
    if (!Number.isSafeInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > MAX_WORKER_MS) fail("worker timeout is outside the reviewed wall-time bound");
    const requestText = encodeSessionRequest(request);
    preflightAllSession(authority, request);
    const nodePath = realpathSync(process.execPath);
    if (statSync(nodePath).size > 256 * 1024 * 1024) fail("Node executable is larger than the pinned runtime bound");
    const nodeBytes = readFileSync(nodePath);
    if (digest(nodeBytes) !== NODE_SHA256) fail("Node executable hash differs from the reviewed feasibility probe");
    const runtimeDir = authority.runtimeDir;
    const bootstrapPath = join(runtimeDir, "bootstrap.mjs");
    const loaderPath = join(runtimeDir, "loader.mjs");
    for (const [path, expected] of [[bootstrapPath, authority.bootstrapSha256], [loaderPath, authority.loaderSha256]] as const) {
      const info = lstatSync(path);
      if (!info.isFile() || info.isSymbolicLink() || info.size > 64 * 1024) fail("generated loader/bootstrap file is missing or outside the size bound");
      if (digest(readFileSync(path)) !== expected) fail("generated loader/bootstrap bytes differ from their source literals");
    }
    const sessionUrl = new URL("./source-session.ts", import.meta.url).href;
    const flags = ["--experimental-strip-types", "--experimental-transform-types", "--experimental-loader", pathToFileURL(loaderPath).href, bootstrapPath];
    const env: NodeJS.ProcessEnv = {};
    for (const name of ["PATH", "HOME", "TMPDIR", "LANG", "LC_ALL", "TZ"]) {
      const value = process.env[name];
      if (value !== undefined) env[name] = value;
    }
    env["WARRANT_V2_SOURCE_MAP"] = authority.configJson;
    env["WARRANT_V2_SESSION_MODULE"] = sessionUrl;
    env["WARRANT_V2_SESSION_REQUEST"] = requestText;
    const result = spawnSync(nodePath, flags, {
      cwd: dirname(bootstrapPath), env, encoding: "utf8", maxBuffer: 8 * 1024 * 1024,
      timeout: timeoutMs, killSignal: "SIGKILL",
    });
    if (sourceDigest(authority.rootPath) !== authority.fullSourceSha256) fail("full source tree changed during the worker run");
    if (result.error !== undefined) {
      const code = Object.hasOwn(result.error, "code") && "code" in result.error && typeof result.error.code === "string"
        ? result.error.code
        : undefined;
      throw new Error(`source-worker: ${code === "ETIMEDOUT" ? "worker exceeded its wall-time bound" : result.error.message}`);
    }
    return { status: result.status, signal: result.signal, stdout: result.stdout, stderr: result.stderr };
  } finally {
    releaseSourceMap(map);
  }
}
