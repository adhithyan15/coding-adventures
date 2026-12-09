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
 * one executable: `$MERMAID_TO_DIAGRAM_IR`, or `mermaid-to-diagram-ir` on PATH.
 * Build it with `cargo build -p mermaid-to-diagram-ir` in
 * `code/programs/rust/mermaid-to-diagram-ir` (MD04).
 */

import type { BlockNode } from "@coding-adventures/document-ast";
import { sourceSha256 } from "@coding-adventures/mermaid-diagram-image";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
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

function run(check: boolean): number {
  const executable = process.env.MERMAID_TO_DIAGRAM_IR ?? "mermaid-to-diagram-ir";
  let problems = 0;
  for (const path of docSources()) {
    for (const source of mermaidFences(parseSource(path, readFileSync(resolve(repoRoot, path), "utf8")).children)) {
      const hash = sourceSha256(source);
      const file = resolve(repoRoot, envelopePath(hash));
      if (existsSync(file)) {
        const cached = JSON.parse(readFileSync(file, "utf8")) as { status?: string; source?: { sha256?: string } };
        if (cached.status === "ok" && cached.source?.sha256 === hash) { console.log(`ok       ${path} ${hash.slice(0, 12)}`); continue; }
        console.log(`STALE    ${path} ${hash.slice(0, 12)}: cached envelope is not an ok envelope for this text`);
        problems += 1;
        continue;
      }
      if (check) { console.log(`MISSING  ${path} ${hash.slice(0, 12)}`); problems += 1; continue; }
      let stdout: string;
      try {
        stdout = execFileSync(executable, [], { input: source, encoding: "utf8", maxBuffer: 1 << 24 });
      } catch (error) {
        // Exit 1 (error) and 2 (unsupported) still print an envelope on stdout; show it.
        stdout = String((error as { stdout?: unknown }).stdout ?? "");
        if (stdout === "") throw new Error(`could not run ${executable}: ${(error as Error).message}`);
      }
      const envelope = JSON.parse(stdout) as { status?: string; error?: { message?: string }; family?: string };
      if (envelope.status !== "ok") {
        console.log(`REFUSED  ${path} ${hash.slice(0, 12)}: ${envelope.status} ${envelope.error?.message ?? envelope.family ?? ""}`);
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
