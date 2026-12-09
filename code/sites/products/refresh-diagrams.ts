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
import { MAX_SOURCE_BYTES, readEnvelope, sourceSha256 } from "@coding-adventures/mermaid-diagram-image";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, statSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, isAbsolute, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { DIAGRAM_CACHE_DIR, envelopePath } from "./diagrams.ts";
import { parseSource } from "./docs-markdown.ts";
import { parseProductModel } from "./model.ts";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "../../..");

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

function run(check: boolean): number {
  // Resolved lazily: `--check` spawns nothing, so it must not need the binary.
  let executable: string | null = null;
  let problems = 0;
  for (const path of docSources()) {
    for (const source of mermaidFences(parseSource(path, readFileSync(resolve(repoRoot, path), "utf8")).children)) {
      const hash = sourceSha256(source);
      const file = resolve(repoRoot, envelopePath(hash));
      if (existsSync(file)) {
        let problem: string | null;
        try { problem = envelopeProblem(readFileSync(file, "utf8"), hash); } catch (error) { problem = `unreadable: ${(error as Error).message}`; }
        if (problem === null) { console.log(`ok       ${path} ${hash.slice(0, 12)}`); continue; }
        console.log(`STALE    ${path} ${hash.slice(0, 12)}: cached envelope is not a usable envelope for this text (${problem})`);
        problems += 1;
        continue;
      }
      if (check) { console.log(`MISSING  ${path} ${hash.slice(0, 12)}`); problems += 1; continue; }
      if (new TextEncoder().encode(source).length > MAX_SOURCE_BYTES) {
        console.log(`REFUSED  ${path} ${hash.slice(0, 12)}: diagram source is larger than ${MAX_SOURCE_BYTES} bytes`);
        problems += 1;
        continue;
      }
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
      mkdirSync(resolve(repoRoot, DIAGRAM_CACHE_DIR), { recursive: true });
      writeFileSync(file, stdout);
      console.log(`wrote    ${path} ${hash.slice(0, 12)}`);
    }
  }
  return problems;
}

if (process.argv[1] !== undefined && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  process.exit(run(process.argv.includes("--check")) === 0 ? 0 : 1);
}
