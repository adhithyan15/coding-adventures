/**
 * refresh-diagrams.ts — (re)build the committed Mermaid envelope cache (MD05 §3.4).
 *
 *     tsx refresh-diagrams.ts            write any missing data/diagrams/<sha256>.envelope.json
 *     tsx refresh-diagrams.ts --check    change nothing; exit 1 if a fence has no usable envelope
 *
 * It finds every ```mermaid fence in the Markdown files the docs pages render,
 * hashes the fence text exactly as the page renderer will, and, for any fence
 * with no cached envelope, runs the Rust `mermaid-to-diagram-ir` CLI (MD04) with
 * the text on stdin and stores its answer.  An envelope that is not `status:
 * "ok"` is *not* stored: the diagram cannot be drawn, so the author learns it
 * here, not from a failed release build.
 *
 * This is the only code in the site that spawns a process, and it spawns exactly
 * one executable: the file `$MERMAID_TO_DIAGRAM_IR` names, which must be an
 * absolute path to an existing file (there is deliberately no PATH lookup: a
 * writable directory earlier on PATH must not be able to substitute the binary).
 * The child gets a 30 s timeout and a source of at most 64 KiB.
 * Build it with `cargo build -p mermaid-to-diagram-ir` in
 * `code/programs/rust/mermaid-to-diagram-ir` (MD04).
 */

import type { BlockNode } from "@coding-adventures/document-ast";
import { boundedSourceSha256, DEFAULT_BOUNDS, MAX_SOURCE_BYTES, readEnvelope } from "@coding-adventures/mermaid-diagram-image";
import { execFileSync } from "node:child_process";
import { closeSync, constants, fstatSync, lstatSync, mkdirSync, openSync, readFileSync, readSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { dirname, isAbsolute, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { DIAGRAM_CACHE_DIR, envelopePath } from "./diagrams.ts";
import { parseSource } from "./docs-markdown.ts";
import { parseProductModel } from "./model.ts";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "../../..");
export type ReadChunk = (descriptor: number, buffer: Buffer, offset: number, length: number, position: number | null) => number;

/** Every Mermaid fence under these blocks, in document order, found with an explicit stack. */
export function mermaidFences(blocks: readonly BlockNode[]): string[] {
  const found: string[] = [];
  const stack: BlockNode[] = [...blocks].reverse();
  while (stack.length > 0) {
    const block = stack.pop()!;
    if (block.type === "code_block" && block.language === "mermaid") found.push(block.value);
    else if (block.type === "fenced_block" && block.name === "mermaid") found.push(block.value);
    else if (block.type === "blockquote") stack.push(...[...block.children].reverse());
    else if (block.type === "list") for (const item of [...block.children].reverse()) stack.push(...[...item.children].reverse() as BlockNode[]);
  }
  return found;
}

/** The Markdown files the docs pages render (generated pages have none). */
function docSources(): string[] {
  const data = resolve(here, "data");
  const paths = new Set<string>();
  for (const name of readdirSync(data).filter(file => file.endsWith(".product"))) {
    const model = parseProductModel(JSON.parse(readFileSync(resolve(data, name), "utf8")), name);
    for (const entry of model.docs) for (const part of entry.parts) paths.add(part.path);
  }
  return [...paths].sort();
}

/** How long the converter may run for one fence before it is killed. */
export const SPAWN_TIMEOUT_MS = 30_000;

/**
 * The converter binary, from `$MERMAID_TO_DIAGRAM_IR`.  Fails loudly unless the
 * value is an absolute path to an existing regular file; never searches PATH.
 */
export function resolveExecutable(value: string | undefined): string {
  const hint = "set MERMAID_TO_DIAGRAM_IR to the absolute path of the built mermaid-to-diagram-ir binary";
  if (value === undefined || value === "") throw new Error(`MERMAID_TO_DIAGRAM_IR is not set: ${hint}`);
  if (!isAbsolute(value)) throw new Error(`MERMAID_TO_DIAGRAM_IR must be an absolute path (got "${value}"): ${hint}`);
  let isFile = false;
  try { isFile = statSync(value).isFile(); } catch { isFile = false; }
  if (!isFile) throw new Error(`MERMAID_TO_DIAGRAM_IR "${value}" is not an existing file: ${hint}`);
  return value;
}

/**
 * Judge a cached or freshly produced envelope with the *same* validator the
 * page renderer uses (`readEnvelope`), plus the hash binding.  Returns `null`
 * when usable, else why not.  Total: corrupt JSON is a reason, not a throw.
 */
export function envelopeProblem(text: string, hash: string): string | null {
  const accepted = readEnvelope(text);
  if (!accepted.ok) return `${accepted.reason}: ${accepted.message}`;
  if (accepted.sourceSha256 !== hash) return "built from different source text";
  return null;
}

function notFound(error: unknown): boolean {
  return typeof error === "object" && error !== null && "code" in error && (error as { code?: unknown }).code === "ENOENT";
}

function refuseCachePath(path: string, expected: "directory" | "file"): void {
  const info = lstatSync(path);
  if (info.isSymbolicLink()) {
    throw new Error(`refusing symbolic link in Mermaid cache ${expected}: ${path}`);
  }
  if (expected === "directory" ? !info.isDirectory() : !info.isFile()) {
    throw new Error(`refusing non-regular Mermaid cache ${expected}: ${path}`);
  }
}

/**
 * Check cache ancestors from the checkout root down. The path-based checks
 * reject links already present; they do not make concurrent ancestor swaps
 * race-free.
 */
function ensureCacheParents(repoRoot: string, file: string, create: boolean): boolean {
  const root = resolve(repoRoot);
  const target = resolve(file);
  const fromRoot = relative(root, target);
  if (fromRoot === "" || fromRoot === ".." || fromRoot.startsWith(`..${sep}`) || isAbsolute(fromRoot)) {
    throw new Error("Mermaid cache path escapes the repository root");
  }
  refuseCachePath(root, "directory");
  const parentParts = dirname(fromRoot).split(sep).filter(part => part !== "" && part !== ".");
  let current = root;
  for (const component of parentParts) {
    current = join(current, component);
    try {
      lstatSync(current);
    } catch (error) {
      if (!notFound(error)) throw error;
      if (!create) return false;
      try { mkdirSync(current); } catch (createError) {
        if (!(typeof createError === "object" && createError !== null && "code" in createError && (createError as { code?: unknown }).code === "EEXIST")) throw createError;
      }
    }
    refuseCachePath(current, "directory");
  }
  return true;
}

function cacheTargetExistsAsRegularFile(file: string): boolean {
  try {
    refuseCachePath(file, "file");
    return true;
  } catch (error) {
    if (notFound(error)) return false;
    throw error;
  }
}

/**
 * Read one already-open cache descriptor, rejecting oversized files before
 * reading and bounding growth to one overflow byte beyond the canonical limit.
 */
export function readBoundedEnvelopeDescriptor(
  descriptor: number,
  file: string,
  readChunk: ReadChunk = (fd, buffer, offset, length, position) => readSync(fd, buffer, offset, length, position),
): string {
  const limit = DEFAULT_BOUNDS.maxEnvelopeBytes;
  const initialSize = fstatSync(descriptor).size;
  if (initialSize > limit) throw new Error(`Mermaid cache file is larger than ${limit} bytes: ${file}`);

  const chunks: Buffer[] = [];
  let totalBytes = 0;
  while (totalBytes <= limit) {
    const buffer = Buffer.alloc(Math.min(64 * 1024, limit + 1 - totalBytes));
    const bytesRead = readChunk(descriptor, buffer, 0, buffer.length, null);
    if (bytesRead === 0) break;
    totalBytes += bytesRead;
    if (totalBytes > limit) throw new Error(`Mermaid cache file grew beyond ${limit} bytes while reading: ${file}`);
    chunks.push(buffer.subarray(0, bytesRead));
  }

  const finalSize = fstatSync(descriptor).size;
  if (finalSize !== totalBytes) throw new Error(`Mermaid cache file changed while reading: ${file}`);
  return Buffer.concat(chunks, totalBytes).toString("utf8");
}

/** Read one bounded cache entry without following a symlinked target or parent. */
export function readEnvelopeCache(
  repoRoot: string,
  file: string,
  readChunk: ReadChunk = (fd, buffer, offset, length, position) => readSync(fd, buffer, offset, length, position),
): string | null {
  if (!ensureCacheParents(repoRoot, file, false) || !cacheTargetExistsAsRegularFile(file)) return null;
  const noFollow = constants.O_NOFOLLOW ?? 0;
  const descriptor = openSync(file, constants.O_RDONLY | noFollow);
  try {
    if (!fstatSync(descriptor).isFile()) throw new Error(`refusing non-regular Mermaid cache file: ${file}`);
    return readBoundedEnvelopeDescriptor(descriptor, file, readChunk);
  } finally {
    closeSync(descriptor);
  }
}

/**
 * Publish a new envelope only. Each missing parent is created after its parent
 * has been checked, and the final name must be absent and is opened exclusively
 * with no-follow flags. Existing entries are never truncated or replaced.
 */
export function writeEnvelopeCache(repoRoot: string, file: string, text: string): void {
  ensureCacheParents(repoRoot, file, true);
  if (cacheTargetExistsAsRegularFile(file)) throw new Error(`refusing to replace existing Mermaid cache file: ${file}`);
  const noFollow = constants.O_NOFOLLOW ?? 0;
  const descriptor = openSync(file, constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL | noFollow, 0o644);
  try {
    if (!fstatSync(descriptor).isFile()) throw new Error(`refusing non-regular Mermaid cache file: ${file}`);
    writeFileSync(descriptor, text);
  } finally {
    closeSync(descriptor);
  }
}

export function runRefreshDiagrams(
  check: boolean,
  sourceEntries?: readonly { readonly path: string; readonly source: string }[],
): number {
  // Resolved lazily: `--check` spawns nothing, so it must not need the binary.
  let executable: string | null = null;
  let problems = 0;
  const entries = sourceEntries ?? docSources().flatMap(path =>
    mermaidFences(parseSource(path, readFileSync(resolve(repoRoot, path), "utf8")).children).map(source => ({ path, source })),
  );
  for (const { path, source } of entries) {
    const hash = boundedSourceSha256(source);
    if (hash === null) {
      console.log(`REFUSED  ${path}: diagram source is larger than ${MAX_SOURCE_BYTES} bytes`);
      problems += 1;
      continue;
    }
    const file = resolve(repoRoot, envelopePath(hash));
    let cached: string | null;
    try { cached = readEnvelopeCache(repoRoot, file); } catch (error) {
      console.log(`STALE    ${path} ${hash.slice(0, 12)}: cached envelope is not a usable envelope for this text (unreadable: ${(error as Error).message})`);
      problems += 1;
      continue;
    }
    if (cached !== null) {
      const problem = envelopeProblem(cached, hash);
      if (problem === null) { console.log(`ok       ${path} ${hash.slice(0, 12)}`); continue; }
      console.log(`STALE    ${path} ${hash.slice(0, 12)}: cached envelope is not a usable envelope for this text (${problem})`);
      problems += 1;
      continue;
    }
    if (check) { console.log(`MISSING  ${path} ${hash.slice(0, 12)}`); problems += 1; continue; }
    executable ??= resolveExecutable(process.env.MERMAID_TO_DIAGRAM_IR);
    let stdout: string;
    try {
      stdout = execFileSync(executable, [], { input: source, encoding: "utf8", maxBuffer: 1 << 24, timeout: SPAWN_TIMEOUT_MS });
    } catch (error) {
      // Exit 1 (error) and 2 (unsupported) still print an envelope on stdout; show it.
      stdout = String((error as { stdout?: unknown }).stdout ?? "");
      if (stdout === "") throw new Error(`could not run ${executable}: ${(error as Error).message}`);
    }
    // Never write what the page renderer would refuse: run the renderer's own
    // validator (schema, bounds, ids, hash binding), not just a status check.
    const refusal = envelopeProblem(stdout, hash);
    if (refusal !== null) {
      console.log(`REFUSED  ${path} ${hash.slice(0, 12)}: ${refusal}`);
      problems += 1;
      continue;
    }
    writeEnvelopeCache(repoRoot, file, stdout);
    console.log(`wrote    ${path} ${hash.slice(0, 12)}`);
  }
  return problems;
}

if (process.argv[1] !== undefined && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exit(runRefreshDiagrams(process.argv.includes("--check")) === 0 ? 0 : 1);
}
