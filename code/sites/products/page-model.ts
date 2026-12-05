/**
 * page-model.ts — the declarative model for the site's prose pages
 * (`data/pages/<name>.page`): /factory/, /factory/lessons/,
 * /factory/playbook/ and /about/.
 *
 * Products have a strict record format (model.ts).  These pages are
 * documents, so they get a small block vocabulary instead: paragraphs, lists,
 * tables, code, a step-by-step flow, and a few *generated* blocks (charts and
 * lesson lists) whose numbers come from files the build reads, never from
 * typed-in prose.  Like model.ts the parser is strict and fail-closed:
 * unknown fields, unknown block types and unsafe links stop the build.
 *
 * Inline text.  Every text field may use three bits of markup, and nothing else:
 *
 *   `code`              a code span
 *   [text](url)         a link; url must be root-relative or https
 *   {{stat:a.b.c}}      a number substituted from portfolio-stats.json
 *
 * Everything else is plain text and is HTML-escaped by the renderer.
 */

export const GENERATED_CHARTS = ["ci", "growth", "ladder"] as const;
export type ChartId = (typeof GENERATED_CHARTS)[number];

export type Block =
  | { readonly t: "p"; readonly text: string }
  | { readonly t: "callout"; readonly text: string }
  | { readonly t: "ul" | "ol"; readonly items: readonly string[] }
  | { readonly t: "table"; readonly caption: string; readonly head: readonly string[]; readonly rows: readonly (readonly string[])[] }
  | { readonly t: "code"; readonly text: string }
  | { readonly t: "flow"; readonly label: string; readonly steps: readonly { readonly title: string; readonly text: string }[] }
  | { readonly t: "chart"; readonly id: ChartId }
  | { readonly t: "lessons-categories" }
  | { readonly t: "lessons-top"; readonly items: readonly TopLesson[] }
  | { readonly t: "recent-lessons"; readonly limit: number | null }
  | { readonly t: "now-building"; readonly perGroup: number | null };

/** One curated lesson: the file is the identity, everything else is read from it. */
export interface TopLesson {
  /** File name in lessons.d, without `.md`. */
  readonly file: string;
  /** One-sentence takeaway, written by hand. */
  readonly takeaway: string;
  /** The merged PR where the fix or the lesson landed; omitted when none is known. */
  readonly pr: number | null;
}

export interface Section {
  readonly id: string;
  readonly title: string;
  readonly blocks: readonly Block[];
}

export interface PageModel {
  /** Site route without slashes at the ends, e.g. `factory/lessons`. */
  readonly route: string;
  readonly title: string;
  readonly description: string;
  readonly lede: string;
  readonly sections: readonly Section[];
}

const ROUTE = /^[a-z0-9]+(?:-[a-z0-9]+)*(?:\/[a-z0-9]+(?:-[a-z0-9]+)*)*$/;
const ID = /^[a-z][a-z0-9-]*$/;
const LESSON_FILE = /^[A-Za-z0-9][A-Za-z0-9._-]*$/;

/** Markup tokens recognised in text (shared with the renderer). */
export const INLINE = /`([^`]+)`|\[([^\]]+)\]\(([^)\s]+)\)|\{\{stat:([A-Za-z0-9_.]+)\}\}/g;

export function parsePageModel(raw: unknown, where = "page"): PageModel {
  const o = obj(raw, where);
  exactKeys(o, ["route", "title", "description", "lede", "sections"], where);
  const route = str(o.route, `${where}.route`);
  if (!ROUTE.test(route)) throw new Error(`${where}.route must be lowercase words joined by dashes and slashes`);
  const seen = new Set<string>();
  const sections = arr(o.sections, `${where}.sections`).map((item, i) => {
    const at = `${where}.sections[${i}]`;
    const s = obj(item, at);
    exactKeys(s, ["id", "title", "blocks"], at);
    const id = str(s.id, `${at}.id`);
    if (!ID.test(id)) throw new Error(`${at}.id must be a lowercase identifier`);
    if (seen.has(id)) throw new Error(`${at}.id duplicates ${id}`);
    seen.add(id);
    return {
      id,
      title: text(s.title, `${at}.title`),
      blocks: arr(s.blocks, `${at}.blocks`).map((b, j) => parseBlock(b, `${at}.blocks[${j}]`)),
    };
  });
  if (sections.length === 0) throw new Error(`${where}.sections must not be empty`);
  return {
    route,
    title: text(o.title, `${where}.title`),
    description: text(o.description, `${where}.description`),
    lede: text(o.lede, `${where}.lede`),
    sections,
  };
}

function parseBlock(raw: unknown, at: string): Block {
  const b = obj(raw, at);
  const t = str(b.t, `${at}.t`);
  switch (t) {
    case "p":
    case "callout":
      exactKeys(b, ["t", "text"], at);
      return { t, text: text(b.text, `${at}.text`) };
    case "ul":
    case "ol":
      exactKeys(b, ["t", "items"], at);
      return { t, items: texts(b.items, `${at}.items`, 1) };
    case "table": {
      exactKeys(b, ["t", "caption", "head", "rows"], at);
      const head = texts(b.head, `${at}.head`, 1);
      const rows = arr(b.rows, `${at}.rows`).map((row, i) => {
        const cells = texts(row, `${at}.rows[${i}]`, 1);
        if (cells.length !== head.length) throw new Error(`${at}.rows[${i}] has ${cells.length} cells, expected ${head.length}`);
        return cells;
      });
      return { t, caption: text(b.caption, `${at}.caption`), head, rows };
    }
    case "code":
      exactKeys(b, ["t", "text"], at);
      return { t, text: str(b.text, `${at}.text`) };
    case "flow":
      exactKeys(b, ["t", "label", "steps"], at);
      return {
        t,
        label: text(b.label, `${at}.label`),
        steps: arr(b.steps, `${at}.steps`).map((step, i) => {
          const s = obj(step, `${at}.steps[${i}]`);
          exactKeys(s, ["title", "text"], `${at}.steps[${i}]`);
          return { title: text(s.title, `${at}.steps[${i}].title`), text: text(s.text, `${at}.steps[${i}].text`) };
        }),
      };
    case "chart": {
      exactKeys(b, ["t", "id"], at);
      const id = str(b.id, `${at}.id`);
      if (!(GENERATED_CHARTS as readonly string[]).includes(id)) {
        throw new Error(`${at}.id must be one of ${GENERATED_CHARTS.join(", ")}`);
      }
      return { t, id: id as ChartId };
    }
    case "lessons-categories":
      exactKeys(b, ["t"], at);
      return { t };
    case "now-building": {
      // `perGroup` caps the items shown per product line (and the in-progress rows) so
      // /factory/ stays small; null shows the full lists, as /factory/now-building/ does.
      exactKeys(b, ["t", "perGroup"], at);
      const perGroup = b.perGroup;
      if (perGroup !== null && (typeof perGroup !== "number" || !Number.isInteger(perGroup) || perGroup <= 0)) {
        throw new Error(`${at}.perGroup must be a positive integer or null`);
      }
      return { t, perGroup };
    }
    case "recent-lessons": {
      exactKeys(b, ["t", "limit"], at);
      const limit = b.limit;
      if (limit !== null && (typeof limit !== "number" || !Number.isInteger(limit) || limit <= 0)) {
        throw new Error(`${at}.limit must be a positive integer or null`);
      }
      return { t, limit };
    }
    case "lessons-top": {
      exactKeys(b, ["t", "items"], at);
      const files = new Set<string>();
      const items = arr(b.items, `${at}.items`).map((item, i) => {
        const l = obj(item, `${at}.items[${i}]`);
        exactKeys(l, ["file", "takeaway", "pr"], `${at}.items[${i}]`);
        const file = str(l.file, `${at}.items[${i}].file`);
        if (!LESSON_FILE.test(file) || file.endsWith(".md")) throw new Error(`${at}.items[${i}].file must be a lesson file name without .md`);
        if (files.has(file)) throw new Error(`${at}.items[${i}].file duplicates ${file}`);
        files.add(file);
        const pr = l.pr;
        if (pr !== null && (typeof pr !== "number" || !Number.isInteger(pr) || pr <= 0)) {
          throw new Error(`${at}.items[${i}].pr must be a positive integer or null`);
        }
        return { file, takeaway: text(l.takeaway, `${at}.items[${i}].takeaway`), pr };
      });
      return { t, items };
    }
    default:
      throw new Error(`${at}.t: unknown block type ${JSON.stringify(t)}`);
  }
}

/** Collect every text string of a page, for the privacy and claims checks. */
export function pageStrings(page: PageModel): string[] {
  return collect(page);
}

function collect(value: unknown): string[] {
  if (typeof value === "string") return [value];
  if (Array.isArray(value)) return value.flatMap(collect);
  if (typeof value === "object" && value !== null) return Object.values(value).flatMap(collect);
  return [];
}

// ─── validators ─────────────────────────────────────────────────────────

/** A non-empty string whose inline links are all safe. */
function text(value: unknown, at: string): string {
  const s = str(value, at);
  for (const match of s.matchAll(INLINE)) {
    if (match[3] !== undefined) checkHref(match[3], at);
  }
  return s;
}

function texts(value: unknown, at: string, min: number): readonly string[] {
  const items = arr(value, at).map((item, i) => text(item, `${at}[${i}]`));
  if (items.length < min) throw new Error(`${at} must have at least ${min} entr${min === 1 ? "y" : "ies"}`);
  return items;
}

/** Links are root-relative, an in-page `#anchor`, or https; never `//host`, `javascript:` or anything with markup characters. */
export function checkHref(link: string, at: string): void {
  const rootRelative = link.startsWith("/") && !link.startsWith("//") && !link.includes("\\");
  const anchor = /^#[A-Za-z][A-Za-z0-9-]*$/.test(link);
  const https = /^https:\/\/[A-Za-z0-9.-]+(?:[/?#][^\s"'<>]*)?$/.test(link);
  if ((!rootRelative && !https && !anchor) || /[\s"'<>]/.test(link)) {
    throw new Error(`${at}: link ${JSON.stringify(link)} must be a root-relative path, an in-page anchor or an https URL`);
  }
}

function obj(value: unknown, at: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new Error(`${at} must be an object`);
  return value as Record<string, unknown>;
}

function exactKeys(value: Record<string, unknown>, keys: readonly string[], at: string): void {
  for (const key of keys) if (!(key in value)) throw new Error(`${at} is missing required field ${JSON.stringify(key)}`);
  for (const key of Object.keys(value)) if (!keys.includes(key)) throw new Error(`${at} has unknown field ${JSON.stringify(key)}`);
}

function str(value: unknown, at: string): string {
  if (typeof value !== "string" || value.trim().length === 0) throw new Error(`${at} must be a non-empty string`);
  return value;
}

function arr(value: unknown, at: string): readonly unknown[] {
  if (!Array.isArray(value)) throw new Error(`${at} must be an array`);
  return value;
}
