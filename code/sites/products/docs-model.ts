/**
 * docs-model.ts — the optional `docs` list of a product record (PF-021).
 *
 * A product that has a documentation site says so in its `.product` file:
 *
 *   "docs": [
 *     { "slug": "overview", "title": "Why a JSON-shaped CLI",
 *       "description": "optional one-line summary for the docs index",
 *       "source": "code/specs/cli-builder-spec.md",
 *       "sections": ["## 1. Overview and Motivation"] },
 *     { "slug": "getting-started", "title": "Getting started",
 *       "source": [ { "path": "code/packages/go/cli-builder/README.md",
 *                     "heading": "Go", "sections": ["## Usage"] } ] },
 *     { "slug": "used-across-the-repository", "title": "Used across the repository",
 *       "source": { "generated": "cli-builder-usage" } }
 *   ]
 *
 * Three kinds of `source`:
 *
 *   a string      one repository Markdown file; `sections` (optional, on the
 *                 entry) names the headings to keep, e.g. "## 2. Spec format".
 *                 A selected heading brings along everything beneath it up to
 *                 the next heading of the same or a higher level.  Without
 *                 `sections` the whole file is rendered, minus its title.
 *   an array      several files on one page, each a part with its own
 *                 optional `heading` (the page-level heading for that part)
 *                 and `sections`.
 *   {generated}   a generator id (docs-generators.ts) that builds the page
 *                 from the repository itself.
 *
 * Because the section choice is data, not code, the page text still comes
 * from the Markdown file: an agent keeps the docs current by editing the
 * spec, and by editing this list only when a heading is renamed.  A heading
 * that no longer exists stops the build; it never silently drops a section.
 *
 * Like the rest of the product model this parser is strict and fail-closed.
 */

export interface DocPart {
  /** Repository-relative path of a `.md` file. */
  readonly path: string;
  /** Page-level (h2) heading for this part; null on a single-source page. */
  readonly heading: string | null;
  /** Headings to keep, as written in the file (`## 3. Foo`); null keeps the whole file. */
  readonly sections: readonly string[] | null;
}

export interface DocEntry {
  readonly slug: string;
  readonly title: string;
  /** One line for the docs index and the page's meta description. */
  readonly description: string | null;
  /** Markdown parts; empty when the page is generated. */
  readonly parts: readonly DocPart[];
  /** Generator id when the page is generated, else null. */
  readonly generated: string | null;
}

const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const GENERATOR_ID = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
/** Repository-relative `.md` path: portable segments, no traversal, no absolute root. */
const MD_PATH = /^(?!\/)(?!.*(?:^|\/)\.\.?(?:\/|$))[A-Za-z0-9._@+-]+(?:\/[A-Za-z0-9._@+-]+)*\.md$/;
/** A section selector is a Markdown heading line: 1 to 6 hashes, a space, the heading text. */
export const SECTION_SELECTOR = /^(#{1,6}) (\S.*)$/;

/** Slugs a docs page may not use: they would collide with the docs index. */
const RESERVED = new Set(["index"]);

export function parseDocs(raw: unknown, where: string): readonly DocEntry[] {
  if (!Array.isArray(raw)) throw new Error(`${where} must be an array`);
  const entries = raw.map((item, i) => parseEntry(item, `${where}[${i}]`));
  if (entries.length === 0) throw new Error(`${where} must not be empty when present`);
  const seen = new Set<string>();
  for (const entry of entries) {
    if (seen.has(entry.slug)) throw new Error(`${where}: duplicate docs slug ${JSON.stringify(entry.slug)}`);
    seen.add(entry.slug);
  }
  return entries;
}

function parseEntry(raw: unknown, at: string): DocEntry {
  const o = object(raw, at);
  allowKeys(o, ["slug", "title", "source"], ["description", "sections"], at);
  const slug = text(o.slug, `${at}.slug`);
  if (!SLUG.test(slug) || RESERVED.has(slug)) throw new Error(`${at}.slug must be lowercase words joined by dashes and not reserved`);
  const title = text(o.title, `${at}.title`);
  const description = o.description === undefined ? null : text(o.description, `${at}.description`);
  const source = o.source;

  if (typeof source === "string") {
    return { slug, title, description, parts: [{ path: mdPath(source, `${at}.source`), heading: null, sections: sections(o.sections, `${at}.sections`) }], generated: null };
  }
  if (Array.isArray(source)) {
    if (o.sections !== undefined) throw new Error(`${at}.sections belongs on each part when source is a list`);
    if (source.length === 0) throw new Error(`${at}.source must not be empty`);
    const parts = source.map((part, i) => {
      const p = `${at}.source[${i}]`;
      const po = object(part, p);
      allowKeys(po, ["path"], ["heading", "sections"], p);
      return {
        path: mdPath(po.path, `${p}.path`),
        heading: po.heading === undefined ? null : text(po.heading, `${p}.heading`),
        sections: sections(po.sections, `${p}.sections`),
      };
    });
    return { slug, title, description, parts, generated: null };
  }
  const go = object(source, `${at}.source`);
  allowKeys(go, ["generated"], [], `${at}.source`);
  if (o.sections !== undefined) throw new Error(`${at}.sections does not apply to a generated page`);
  const id = text(go.generated, `${at}.source.generated`);
  if (!GENERATOR_ID.test(id)) throw new Error(`${at}.source.generated must be a generator id`);
  return { slug, title, description, parts: [], generated: id };
}

function sections(value: unknown, at: string): readonly string[] | null {
  if (value === undefined) return null;
  if (!Array.isArray(value) || value.length === 0) throw new Error(`${at} must be a non-empty array of heading lines`);
  return value.map((item, i) => {
    const line = text(item, `${at}[${i}]`);
    if (!SECTION_SELECTOR.test(line)) throw new Error(`${at}[${i}] must be a heading line such as "## 1. Overview", got ${JSON.stringify(line)}`);
    return line;
  });
}

function mdPath(value: unknown, at: string): string {
  const path = text(value, at);
  if (!MD_PATH.test(path)) throw new Error(`${at} must be a repository-relative path to a .md file`);
  return path;
}

function object(value: unknown, at: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new Error(`${at} must be an object`);
  return value as Record<string, unknown>;
}

function text(value: unknown, at: string): string {
  if (typeof value !== "string" || value.trim().length === 0) throw new Error(`${at} must be a non-empty string`);
  return value;
}

function allowKeys(o: Record<string, unknown>, required: readonly string[], optional: readonly string[], at: string): void {
  for (const key of required) if (!(key in o)) throw new Error(`${at} is missing required field ${JSON.stringify(key)}`);
  for (const key of Object.keys(o)) {
    if (!required.includes(key) && !optional.includes(key)) throw new Error(`${at} has unknown field ${JSON.stringify(key)}`);
  }
}
