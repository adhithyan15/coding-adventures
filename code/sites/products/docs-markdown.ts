/**
 * docs-markdown.ts — repository Markdown → the HTML of one docs page (PF-021).
 *
 * The pipeline for one Markdown part:
 *
 *   bytes ──forme-parse-markdown stage──▶ DocumentNode        (the same stage the blog runs)
 *         ──selectSections──────────────▶ the chosen blocks    (headings named in the docs entry)
 *         ──shiftHeadings───────────────▶ levels fitted under the page's own h1 (and part h2)
 *         ──renderBlocks────────────────▶ HTML with
 *                                          · stable heading anchors (`#id`, GitHub-style slugs)
 *                                          · repository-relative links rewritten to GitHub, or to
 *                                            another docs page when the target is one
 *                                          · fenced code in a labelled `<figure>`
 *                                          · tables in a keyboard-scrollable wrapper
 *                                          · raw HTML and images dropped (a docs page must not
 *                                            load anything remote, and must not trust inline HTML)
 *
 * Everything here is a pure function of the Markdown bytes and the docs
 * entry, so the page is deterministic and two clean builds are byte-identical.
 *
 * The link rewriting needs to know which headings exist on which docs page, so
 * the work is split in two phases: `prepareBlocks` (parse, select, shift, number
 * headings) for every page first, then `renderBlocks` once all anchors are known.
 */

import type { BlockNode, DocumentNode, HeadingNode, InlineNode, ListChildNode } from "@coding-adventures/document-ast";
import { renderHighlightedCode, toHtml } from "@coding-adventures/document-ast-to-html";
import { highlightDetailed } from "@coding-adventures/forme-doc-syntax-highlighter";
import { createRepositoryTokenizer } from "@coding-adventures/forme-doc-syntax-highlighter/src/grammars.js";
import { slugify } from "@coding-adventures/forme-doc-heading-anchors";
import { buildLogicalIdFrom, computeBinaryRevisionId } from "@coding-adventures/forme-identity";
import parseMarkdown from "@coding-adventures/forme-parse-markdown";
import type { ContentNode, ContentSource } from "@coding-adventures/forme-types";
import type { DiagramFigure, DiagramProvider } from "@coding-adventures/mermaid-diagram-image";
import { posix } from "node:path";
import { REPO_URL, attr, html, preOpen } from "./site-shell.ts";
import { SECTION_SELECTOR, type DocPart } from "./docs-model.ts";

// ─── parsing through the Forme stage ────────────────────────────────────

/** A fixed identity: docs sources are not persisted, and the parse stage only passes it through. */
const FIXED_IDENTITY = buildLogicalIdFrom(0, new Uint8Array(10));

/**
 * Run the real `forme-parse-markdown` stage on one repository file.  The stage
 * is a pure per-item transform (no capabilities), so calling `run` directly is
 * the same computation the orchestrator would schedule; only the scheduling
 * (and so the stage cache) is missing.  See the README's stress-test notes.
 */
export function parseSource(path: string, text: string): DocumentNode {
  const bytes = new TextEncoder().encode(text);
  const source: ContentSource = {
    path,
    bytes,
    mimeType: "text/markdown",
    identity: FIXED_IDENTITY,
    revision: computeBinaryRevisionId(bytes),
    providerMeta: {},
  };
  const node = (parseMarkdown.run as unknown as (input: ContentSource, config: unknown, ctx: unknown) => ContentNode)(source, {}, {});
  return node.document;
}

// ─── section selection ──────────────────────────────────────────────────

/** Plain text of inline nodes (headings, link labels): no markup, code spans keep their text. */
export function plainText(nodes: readonly InlineNode[]): string {
  return nodes.map(node => {
    switch (node.type) {
      case "text": return node.value;
      case "code_span": return node.value;
      case "emphasis": case "strong": case "strikethrough": case "link": return plainText(node.children);
      case "image": return node.alt;
      case "autolink": return node.destination;
      case "soft_break": case "hard_break": return " ";
      default: return "";
    }
  }).join("");
}

/**
 * The blocks a docs entry keeps.  With no selectors, the whole file below its
 * first `# ` title.  With selectors, each named heading plus everything under
 * it, in the order the selectors list them.  Throws when a heading is not found
 * (a renamed spec heading must be noticed, not skipped).
 */
export function selectSections(blocks: readonly BlockNode[], selectors: readonly string[] | null, path: string): BlockNode[] {
  if (selectors === null) {
    const first = blocks[0];
    return first !== undefined && first.type === "heading" && first.level === 1 ? blocks.slice(1) as BlockNode[] : [...blocks];
  }
  const out: BlockNode[] = [];
  for (const selector of selectors) {
    const match = SECTION_SELECTOR.exec(selector)!;
    const level = match[1]!.length;
    const wanted = match[2]!.trim();
    const start = blocks.findIndex(b => b.type === "heading" && b.level === level && plainText(b.children).trim() === wanted);
    if (start < 0) throw new Error(`docs: ${path} has no heading ${JSON.stringify(selector)}`);
    let end = start + 1;
    while (end < blocks.length) {
      const next = blocks[end]!;
      if (next.type === "heading" && next.level <= level) break;
      end += 1;
    }
    out.push(...blocks.slice(start, end));
  }
  return out;
}

/**
 * Re-level headings so the part's top heading lands on `topLevel`.  `fileTop`
 * is the level of the shallowest heading kept (the selected heading, or `##` for
 * a whole file whose `#` title was dropped).  Levels clamp to 6.
 */
export function shiftHeadings(blocks: readonly BlockNode[], fileTop: number, topLevel: number): BlockNode[] {
  return blocks.map(block => block.type === "heading"
    ? { ...block, level: Math.min(6, Math.max(1, topLevel + (block.level - fileTop))) as HeadingNode["level"] }
    : block);
}

// ─── headings ───────────────────────────────────────────────────────────

export interface PageHeading {
  readonly level: number;
  readonly id: string;
  readonly text: string;
}

/** A part after parse/select/shift, with its heading ids assigned. */
export interface PreparedPart {
  readonly part: DocPart;
  readonly blocks: readonly BlockNode[];
  readonly headings: readonly PageHeading[];
}

/**
 * Parse, select and shift one part, then give its headings stable ids.
 * `used` is the page-wide set of ids already taken (so ids never collide on a
 * page); a part with a heading passes that heading's id as `prefixId`, so its
 * inner ids read `go-usage` and do not move when another part is added before it.
 */
export function prepareBlocks(part: DocPart, text: string, topLevel: number, used: Set<string>, prefixId: string | null): PreparedPart {
  const document = parseSource(part.path, text);
  const selected = selectSections(document.children, part.sections, part.path);
  const heads = selected.filter((b): b is HeadingNode => b.type === "heading");
  const fileTop = part.sections === null ? 2 : Math.min(...heads.map(h => h.level));
  const shifted = shiftHeadings(selected, fileTop, topLevel);
  const prefix = prefixId === null ? "" : `${prefixId}-`;
  const headings: PageHeading[] = [];
  const anchored = shifted.map(block => {
    if (block.type !== "heading") return block;
    const label = plainText(block.children).trim();
    const id = unique(`${prefix}${slugify(label)}`.replace(/^-+|-+$/g, "") || "section", used);
    headings.push({ level: block.level, id, text: label });
    return { ...block, id } as BlockNode;
  });
  return { part, blocks: anchored, headings };
}

/** GitHub-style de-duplication: the first keeps the bare slug, later ones get -1, -2, ... */
function unique(base: string, used: Set<string>): string {
  let id = base;
  for (let n = 1; used.has(id); n += 1) id = `${base}-${n}`;
  used.add(id);
  return id;
}

// ─── links ──────────────────────────────────────────────────────────────

/** What the link rewriter needs to know about the docs site being built. */
export interface LinkContext {
  /** Repository path of the Markdown file the link came from. */
  readonly sourcePath: string;
  /** Docs pages by the repository file they render, so a link to a spec can stay on the site. */
  readonly pages: ReadonlyMap<string, readonly { readonly href: string; readonly ids: ReadonlySet<string> }[]>;
  /**
   * MD05: when present, a `mermaid` fence is drawn as an `<img>` figure produced at
   * build time.  When absent, a `mermaid` fence is an ordinary code figure (the
   * behaviour before MD05, and what the unit tests that do not care about
   * diagrams still get).
   */
  readonly diagrams?: DiagramProvider;
  /** Makes figure ids unique across the parts of one page (`p0`, `p1`, ...). */
  readonly idPrefix?: string;
}

/** `https://github.com/.../blob|tree/main/<path>`; no extension or a trailing slash means a directory. */
export function githubUrl(path: string, fragment = ""): string {
  const kind = /\.[A-Za-z0-9]+$/.test(path) ? "blob" : "tree";
  return `${REPO_URL}/${kind}/main/${path}${fragment}`;
}

/**
 * Rewrite one link destination.  Returns null when the link has nowhere safe to
 * go (it escapes the repository, or uses a scheme other than http(s)/mailto),
 * and the caller then keeps just the link text.
 */
export function rewriteDestination(destination: string, context: LinkContext): string | null {
  if (/^https?:\/\//i.test(destination) || /^mailto:/i.test(destination)) return destination;
  if (/^[a-z][a-z0-9+.-]*:/i.test(destination) || destination.startsWith("//")) return null;
  const hash = destination.indexOf("#");
  const rawPath = hash < 0 ? destination : destination.slice(0, hash);
  const fragment = hash < 0 ? "" : destination.slice(hash);
  // A bare `#fragment` points inside the source file itself.
  const target = rawPath === ""
    ? context.sourcePath
    : rawPath.startsWith("/") ? posix.normalize(rawPath.slice(1)) : posix.normalize(posix.join(posix.dirname(context.sourcePath), rawPath));
  if (target.startsWith("..") || target === "." || target === "") return null;
  const trimmed = target.replace(/\/$/, "");
  const wanted = fragment.slice(1);
  for (const page of context.pages.get(trimmed) ?? []) {
    if (wanted === "") return page.href;
    if (page.ids.has(wanted)) return `${page.href}${fragment}`;
  }
  return githubUrl(trimmed, fragment);
}

// ─── rendering ──────────────────────────────────────────────────────────

/** Render prepared blocks to HTML, applying the link, code, table and raw-HTML rules. */
export function renderBlocks(blocks: readonly BlockNode[], context: LinkContext): string {
  const counter = { tables: 0, diagrams: 0 };
  const transformed = blocks.map(block => transformBlock(block, context, counter)).filter((b): b is BlockNode => b !== null);
  return toHtml({ type: "document", children: transformed }, {});
}

function raw(value: string): BlockNode {
  return { type: "raw_block", format: "html", value };
}

/**
 * How deep blockquotes and lists may nest before we stop recursing.  A README
 * with a few thousand nested ">" would otherwise overflow the stack in this
 * transform (and in the HTML emitter after it) and fail the whole site build.
 * Real documents never nest past a handful of levels, so 64 is generous.
 */
export const MAX_BLOCK_DEPTH = 64;

/**
 * Every text value under a node, found with an explicit stack so that the
 * walk itself cannot overflow on the pathological input it exists to tame.
 */
function flatText(root: unknown): string {
  const parts: string[] = [];
  const stack: unknown[] = [root];
  while (stack.length > 0) {
    const node = stack.pop() as { value?: unknown; children?: unknown[] } | null;
    if (node === null || typeof node !== "object") continue;
    if (typeof node.value === "string") parts.push(node.value);
    if (Array.isArray(node.children)) for (let i = node.children.length - 1; i >= 0; i--) stack.push(node.children[i]);
  }
  return parts.join(" ");
}

function transformBlock(block: BlockNode, context: LinkContext, counter: { tables: number; diagrams: number }, depth = 0): BlockNode | null {
  if (depth > MAX_BLOCK_DEPTH && (block.type === "blockquote" || block.type === "list")) {
    return raw(`<p>${html(flatText(block))}</p>\n`);
  }
  switch (block.type) {
    case "heading": {
      const id = (block as HeadingNode & { id?: string }).id;
      const inner = toHtml({ type: "document", children: [{ ...block, level: 1, children: mapInlines(block.children, context) }] }, {}).replace(/^<h1>|<\/h1>\n?$/g, "");
      const h = block.level;
      // Tables of contents use the id; the "#" link is a permalink (screen readers get its label).
      return id === undefined
        ? raw(`<h${h}>${inner}</h${h}>\n`)
        : raw(`<h${h} id="${attr(id)}">${inner} <a class="anchor" href="#${attr(id)}" aria-label="Link to this section">#</a></h${h}>\n`);
    }
    case "code_block": return raw(fence(block.language, block.value, context, counter));
    case "fenced_block": return raw(fence(block.name, block.value, context, counter));
    case "raw_block": return null;
    case "table": {
      const table = toHtml({ type: "document", children: [mapInlinesInTable(block, context)] }, {});
      counter.tables += 1;
      return raw(`<div class="table-scroll" role="region" aria-label="Table ${counter.tables}" tabindex="0">${table}</div>\n`);
    }
    case "paragraph": return { ...block, children: mapInlines(block.children, context) };
    case "blockquote": return { ...block, children: kids(block.children, context, counter, depth + 1) };
    case "list": return { ...block, children: block.children.map(item => ({ ...item, children: kids(item.children, context, counter, depth + 1) }) as ListChildNode) };
    default: return block;
  }
}

function kids(children: readonly BlockNode[], context: LinkContext, counter: { tables: number; diagrams: number }, depth: number): BlockNode[] {
  return children.map(child => transformBlock(child, context, counter, depth)).filter((b): b is BlockNode => b !== null);
}

function mapInlinesInTable(table: Extract<BlockNode, { type: "table" }>, context: LinkContext): BlockNode {
  return { ...table, children: table.children.map(row => ({ ...row, children: row.children.map(cell => ({ ...cell, children: mapInlines(cell.children, context) })) })) };
}

/** Rewrite links, drop images (as their alt text) and raw inline HTML. */
function mapInlines(nodes: readonly InlineNode[], context: LinkContext): InlineNode[] {
  const out: InlineNode[] = [];
  for (const node of nodes) {
    switch (node.type) {
      case "link": {
        const children = mapInlines(node.children, context);
        const destination = rewriteDestination(node.destination, context);
        if (destination === null) out.push(...children);
        else out.push({ ...node, destination, children });
        break;
      }
      case "image": out.push({ type: "text", value: node.alt }); break;
      case "raw_inline": break;
      case "emphasis": case "strong": case "strikethrough": out.push({ ...node, children: mapInlines(node.children, context) } as InlineNode); break;
      case "autolink": out.push(node); break;
      default: out.push(node);
    }
  }
  return out;
}

/**
 * A labelled code block.  The label is the fence's language word (`go`,
 * `rust`, `json`), or "text" when the fence names none, so a reader of any
 * assistive technology knows what they are looking at.  `tabindex="0"` makes
 * the scrollable block reachable by keyboard.
 */
const syntaxTokenizer = createRepositoryTokenizer();

function codeFigure(language: string | null, value: string): string {
  const lang = language !== null && /^[A-Za-z0-9_+#.-]+$/.test(language) ? language : null;
  const label = lang ?? "text";
  const cls = lang === null ? "" : ` class="language-${attr(lang)}"`;
  const result = language === "mermaid" ? null : highlightDetailed(value, language, { tokenizer: syntaxTokenizer });
  const rendered = result?.reason === "highlighted" ? renderHighlightedCode(value, result.spans) : html(value);
  return `<figure class="code"><figcaption>${html(label)}</figcaption>${preOpen(`${label} code sample`)}<code${cls}>${rendered}</code></pre></figure>\n`;
}

// ─── Mermaid figures (MD05) ─────────────────────────────────────────────

/** A fence: a Mermaid diagram when a provider is wired and the language says so, else code. */
function fence(language: string | null, value: string, context: LinkContext, counter: { diagrams: number }): string {
  if (context.diagrams === undefined || language !== "mermaid") return codeFigure(language, value);
  counter.diagrams += 1;
  const id = `${context.idPrefix ?? "p"}-diagram-${counter.diagrams}`;
  try {
    return diagramFigure(context.diagrams.figure(value), value, id);
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    throw new Error(`diagram release check failed for ${context.sourcePath}#${id}: ${message}`);
  }
}

/** Relationship lists up to this long are shown in full; longer ones sit in a native `<details>`. */
export const MAX_VISIBLE_RELATIONS = 12;

/**
 * The page markup for one diagram (MD05 §3.3, §3.7, §3.8).
 *
 * - success: `<figure>` with the `<img>` (intrinsic size reserves its space, CSS
 *   scales it), a caption, the complete relationship list as ordinary text, the
 *   escaped source in a `<details>`, and, for a drawing too wide to read at 320px,
 *   a labelled keyboard-focusable scroll region with visible instructions and a
 *   link to the full-size asset (MD03 §5);
 * - failure: the source as a normal code figure followed by a visible note.  Never an `<img>`.
 *
 * Every string that came from the diagram is escaped here; the figure is data.
 */
export function diagramFigure(figure: DiagramFigure, source: string, id: string): string {
  if (figure.kind === "fallback") {
    return `${codeFigure("mermaid", source)}<p class="diagram-note" role="note"><strong>Diagram not drawn.</strong> ${html(figure.message)} (${html(figure.reason)}). The Mermaid source is shown above; GitHub draws it from the same text.</p>\n`;
  }
  const kind = figure.family === "state" ? "State diagram" : "Flowchart";
  const titleId = `${id}-title`;
  const descriptionId = `${id}-description`;
  const hintId = `${id}-hint`;
  const relationsId = `${id}-relationships`;
  const title = figure.title?.trim() || figure.alt;
  const img = `<img src="${attr(figure.src)}" alt="${attr(figure.alt)}" width="${figure.width}" height="${figure.height}" loading="lazy" decoding="async">`;
  const frame = figure.dense
    ? `<div class="diagram-frame diagram-scroll" role="region" tabindex="0" aria-labelledby="${attr(titleId)}" aria-describedby="${attr(hintId)}">${img}</div>\n<p class="diagram-hint" id="${attr(hintId)}">This diagram is wider than the text column. Scroll sideways inside the frame, or <a href="${attr(figure.src)}">open the full-size image</a>.</p>`
    : `<div class="diagram-frame">${img}</div>`;
  const items = figure.relations.map(line => `<li>${html(line)}</li>`).join("");
  const relations = figure.relations.length <= MAX_VISIBLE_RELATIONS
    ? `<ul id="${attr(relationsId)}" class="diagram-relations">${items}</ul>`
    : `<details id="${attr(relationsId)}" class="diagram-relations"><summary>Relationships in this diagram (${figure.relations.length})</summary><ul>${items}</ul></details>`;
  const description = `<p class="diagram-description" id="${attr(descriptionId)}">${html(figure.description)}</p>`;
  const markup = `<figure class="diagram" aria-labelledby="${attr(titleId)}" aria-describedby="${attr(descriptionId)}">\n${frame}\n<figcaption><span class="diagram-title" id="${attr(titleId)}">${html(title)}</span> <a href="${attr(figure.src)}">Full-size image (${html(kind)})</a></figcaption>\n${description}\n${relations}\n<details class="diagram-source"><summary>Mermaid source</summary><pre tabindex="0" role="region" aria-label="Mermaid source"><code class="language-mermaid">${html(source)}</code></pre></details>\n</figure>\n`;
  const issues = validateDiagramFigureMarkup(markup, id, figure);
  if (issues.length > 0) throw new Error(`diagram ${id} failed accessibility release checks: ${issues.join("; ")}`);
  return markup;
}

/** Structural release checks over the exact native HTML emitted for one figure. */
export function validateDiagramFigureMarkup(
  markup: string,
  diagramId: string,
  figure: Extract<DiagramFigure, { kind: "image" }>,
): string[] {
  const issues: string[] = [];
  const ids = [...markup.matchAll(/\bid="([^"]+)"/g)].map(match => match[1]!);
  const idCounts = new Map<string, number>();
  for (const value of ids) idCounts.set(value, (idCounts.get(value) ?? 0) + 1);
  for (const [value, count] of idCounts) if (count !== 1) issues.push(`id ${value} is duplicated`);
  for (const [, references] of markup.matchAll(/\baria-(?:labelledby|describedby)="([^"]*)"/g)) {
    for (const target of references!.split(/\s+/).filter(Boolean)) {
      if (idCounts.get(target) !== 1) issues.push(`ID reference ${target} does not resolve exactly once`);
    }
  }
  if (!markup.includes(`<figure class="diagram"`) || !markup.includes("<figcaption>")) issues.push("native figure or figcaption is missing");
  const img = markup.match(/<img\b[^>]*\balt="([^"]*)"/);
  if (img === null || img[1]!.trim() === "") issues.push("image alt text is missing");
  if (!markup.includes(`<span class="diagram-title" id="${attr(`${diagramId}-title`)}">`)) issues.push("authored title is not linked from the figure");
  if (!markup.includes(`<p class="diagram-description" id="${attr(`${diagramId}-description`)}">`)) issues.push("description is not linked from the figure");
  const actualRelations = [...markup.matchAll(/<li>(.*?)<\/li>/g)].map(match => match[1]!);
  const expectedRelations = figure.relations.map(line => html(line));
  if (actualRelations.length !== expectedRelations.length || actualRelations.some((line, index) => line !== expectedRelations[index])) {
    issues.push("complete relationship explanation is missing or out of order");
  }
  if (figure.dense && !/class="diagram-frame diagram-scroll"[^>]*role="region"[^>]*tabindex="0"[^>]*aria-labelledby="[^"]+"[^>]*aria-describedby="[^"]+"/.test(markup)) {
    issues.push("dense diagram scroll region is not labelled and keyboard focusable");
  }
  return issues;
}
