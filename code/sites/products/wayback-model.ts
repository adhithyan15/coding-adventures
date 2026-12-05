/**
 * wayback-model.ts — the declarative model for the "Wayback machine"
 * collection page (`data/wayback.collection`, rendered at
 * `/products/wayback/`).
 *
 * The repository is a bit of a wayback machine: it brings old technology back
 * to life, to understand and appreciate the ingenuity of the people who built
 * it and the constraints they had to work within.  This page is the front
 * door for that idea: one card per rebuilt machine, language, program or
 * protocol, grouped into five sections.  (Each simulator will later get its
 * own package landing page, PF-020; until then a card links straight to the
 * source and the spec.)
 *
 * Like the product and prose models, the parser is strict and fail-closed:
 * unknown fields, an unknown status, a year with no source, a link that could
 * escape the site, or a duplicate id stops the build.  Everything that needs
 * the repository (do the source paths exist at HEAD?  is `Live` backed by a
 * deployed route?) lives in claims.ts, because it needs git.
 *
 * File shape (JSON):
 *
 *   { "route": "products/wayback", "title", "description", "lede",
 *     "intro": [paragraph, ...],
 *     "sections": [ { "id", "title", "intro", "subpage"?, "groups": [
 *         { "title": string | null, "entries": [ Entry, ... ] } ] } ] }
 *
 *   Entry = { "id", "name",
 *             "year": string | null, "yearSource": path | null,
 *             "what": one line,
 *             "status": Live | Ready | Prototype | Research | Spec,
 *             "sources": [path, ...], "spec": path | null,
 *             "demo": { "href": "/site/route/", "label" } | null,
 *             "product": product slug | null,
 *             "note": string | null }
 *
 * Honesty rules baked into the shape: `year` is optional, and when it is
 * present `yearSource` must name the repository file that states it.  If we
 * cannot find a source, the year is left out rather than guessed.
 */

import { STATUSES, type Status } from "./model.ts";
import { checkHref } from "./page-model.ts";

export interface WaybackDemo {
  /** Root-relative site route, e.g. `/eniac/`. */
  readonly href: string;
  readonly label: string;
}

export interface WaybackEntry {
  readonly id: string;
  readonly name: string;
  /** Original year or era, exactly as the source states it; null when no source states one. */
  readonly year: string | null;
  /** Repository path of the file that states the year (required iff `year` is set). */
  readonly yearSource: string | null;
  /** One line: what was rebuilt, and what constraint or ingenuity it shows. */
  readonly what: string;
  readonly status: Status;
  readonly sources: readonly string[];
  readonly spec: string | null;
  readonly demo: WaybackDemo | null;
  /** Slug of a product page (`data/<slug>.product`) that covers this entry. */
  readonly product: string | null;
  /** A short caveat shown on the card, e.g. "the live page deploys with an open pull request". */
  readonly note: string | null;
}

export interface WaybackGroup {
  /** Sub-heading inside a section (the gate-level zoo is grouped by era); null for a flat section. */
  readonly title: string | null;
  readonly entries: readonly WaybackEntry[];
}

export interface WaybackSection {
  readonly id: string;
  readonly title: string;
  readonly intro: string;
  readonly groups: readonly WaybackGroup[];
  /**
   * When set, the section's cards live on their own page at
   * `/products/wayback/<subpage>/` and the main page carries a compact index
   * of names that link there.  Used for the gate-level zoo, whose 44 cards were
   * more than half of the page's bytes: Lighthouse's simulated network turns
   * every kilobyte into first-paint time, and collapsed `<details>` do not help
   * because their content is still downloaded.  null keeps the cards inline.
   */
  readonly subpage: string | null;
}

export interface WaybackCollection {
  readonly route: string;
  readonly title: string;
  readonly description: string;
  readonly lede: string;
  readonly intro: readonly string[];
  readonly sections: readonly WaybackSection[];
}

/** The route is fixed: the page lives under `products/`, which this deploy already owns. */
export const WAYBACK_ROUTE = "products/wayback";
/** The product slug that must never be used, because `/products/wayback/` is this page. */
export const WAYBACK_SLUG = "wayback";

const ID = /^[a-z][a-z0-9-]*$/;
const REPO_PATH = /^[A-Za-z0-9][A-Za-z0-9._\-\/]*$/;
const YEAR = /^(?:late )?\d{4}s?(?:[–-]\d{2,4})?$/;

export function parseWaybackCollection(raw: unknown, where = "wayback.collection"): WaybackCollection {
  const o = obj(raw, where);
  exactKeys(o, ["route", "title", "description", "lede", "intro", "sections"], where);
  const route = str(o.route, `${where}.route`);
  if (route !== WAYBACK_ROUTE) throw new Error(`${where}.route must be ${JSON.stringify(WAYBACK_ROUTE)}`);
  const ids = new Set<string>();
  const sectionIds = new Set<string>();
  const subpages = new Set<string>();
  const sections = arr(o.sections, `${where}.sections`).map((item, i) => {
    const at = `${where}.sections[${i}]`;
    const s = obj(item, at);
    exactKeys(s, ["id", "title", "intro", "groups"], at, ["subpage"]);
    const id = str(s.id, `${at}.id`);
    if (!ID.test(id)) throw new Error(`${at}.id must be a lowercase identifier`);
    if (sectionIds.has(id)) throw new Error(`${at}.id duplicates ${id}`);
    sectionIds.add(id);
    const groups = arr(s.groups, `${at}.groups`).map((g, j) => {
      const gat = `${at}.groups[${j}]`;
      const group = obj(g, gat);
      exactKeys(group, ["title", "entries"], gat);
      const entries = arr(group.entries, `${gat}.entries`).map((e, k) => parseEntry(e, `${gat}.entries[${k}]`, ids));
      if (entries.length === 0) throw new Error(`${gat}.entries must not be empty`);
      return { title: group.title === null ? null : str(group.title, `${gat}.title`), entries };
    });
    if (groups.length === 0) throw new Error(`${at}.groups must not be empty`);
    const subpage = s.subpage === undefined ? null : str(s.subpage, `${at}.subpage`);
    if (subpage !== null && !ID.test(subpage)) throw new Error(`${at}.subpage must be a lowercase identifier`);
    if (subpage !== null && subpages.has(subpage)) throw new Error(`${at}.subpage duplicates ${subpage}`);
    if (subpage !== null) subpages.add(subpage);
    return { id, title: str(s.title, `${at}.title`), intro: str(s.intro, `${at}.intro`), groups, subpage };
  });
  if (sections.length === 0) throw new Error(`${where}.sections must not be empty`);
  const intro = arr(o.intro, `${where}.intro`).map((p, i) => str(p, `${where}.intro[${i}]`));
  if (intro.length === 0) throw new Error(`${where}.intro must not be empty`);
  return {
    route,
    title: str(o.title, `${where}.title`),
    description: str(o.description, `${where}.description`),
    lede: str(o.lede, `${where}.lede`),
    intro,
    sections,
  };
}

function parseEntry(raw: unknown, at: string, ids: Set<string>): WaybackEntry {
  const e = obj(raw, at);
  exactKeys(e, ["id", "name", "year", "yearSource", "what", "status", "sources", "spec", "demo", "product", "note"], at);
  const id = str(e.id, `${at}.id`);
  if (!ID.test(id)) throw new Error(`${at}.id must be a lowercase identifier`);
  if (ids.has(id)) throw new Error(`${at}.id duplicates ${id}`);
  ids.add(id);

  const year = e.year === null ? null : str(e.year, `${at}.year`);
  if (year !== null && !YEAR.test(year)) throw new Error(`${at}.year ${JSON.stringify(year)} must look like 1949, 1955–1959, 1970s or late 1970s`);
  const yearSource = e.yearSource === null ? null : repoPath(e.yearSource, `${at}.yearSource`);
  if (year !== null && yearSource === null) throw new Error(`${at}.yearSource is required when a year is given (omit the year if no file states it)`);
  if (year === null && yearSource !== null) throw new Error(`${at}.yearSource is set but year is null`);

  const status = str(e.status, `${at}.status`);
  if (!(STATUSES as readonly string[]).includes(status)) throw new Error(`${at}.status must be one of ${STATUSES.join(", ")}`);

  const sources = arr(e.sources, `${at}.sources`).map((p, i) => repoPath(p, `${at}.sources[${i}]`));
  if (sources.length === 0) throw new Error(`${at}.sources must name at least one repository path`);
  if (new Set(sources).size !== sources.length) throw new Error(`${at}.sources has a duplicate path`);

  let demo: WaybackDemo | null = null;
  if (e.demo !== null) {
    const d = obj(e.demo, `${at}.demo`);
    exactKeys(d, ["href", "label"], `${at}.demo`);
    const href = str(d.href, `${at}.demo.href`);
    checkHref(href, `${at}.demo.href`);
    demo = { href, label: str(d.label, `${at}.demo.label`) };
  }
  if (status === "Live" && demo === null) throw new Error(`${at}: status Live needs a demo link`);

  const product = e.product === null ? null : str(e.product, `${at}.product`);
  if (product !== null && !/^[a-z][a-z0-9-]*$/.test(product)) throw new Error(`${at}.product must be a product slug`);

  return {
    id,
    name: str(e.name, `${at}.name`),
    year,
    yearSource,
    what: str(e.what, `${at}.what`),
    status: status as Status,
    sources,
    spec: e.spec === null ? null : repoPath(e.spec, `${at}.spec`),
    demo,
    product,
    note: e.note === null ? null : str(e.note, `${at}.note`),
  };
}

/** Every entry of the collection, in page order. */
export function waybackEntries(collection: WaybackCollection): WaybackEntry[] {
  return collection.sections.flatMap(s => s.groups.flatMap(g => g.entries));
}

/** Every string of the collection, for the privacy deny-list. */
export function waybackStrings(collection: WaybackCollection): string[] {
  return collect(collection);
}

function collect(value: unknown): string[] {
  if (typeof value === "string") return [value];
  if (Array.isArray(value)) return value.flatMap(collect);
  if (typeof value === "object" && value !== null) return Object.values(value).flatMap(collect);
  return [];
}

// ─── validators ─────────────────────────────────────────────────────────

/** A repository path: relative, no `..`, no backslashes or markup characters. */
function repoPath(value: unknown, at: string): string {
  const p = str(value, at);
  if (!REPO_PATH.test(p) || p.split("/").includes("..") || p.endsWith("/")) {
    throw new Error(`${at}: ${JSON.stringify(p)} must be a relative repository path without a trailing slash`);
  }
  return p;
}

function obj(value: unknown, at: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new Error(`${at} must be an object`);
  return value as Record<string, unknown>;
}

function exactKeys(value: Record<string, unknown>, keys: readonly string[], at: string, optional: readonly string[] = []): void {
  for (const key of keys) if (!(key in value)) throw new Error(`${at} is missing required field ${JSON.stringify(key)}`);
  for (const key of Object.keys(value)) if (!keys.includes(key) && !optional.includes(key)) throw new Error(`${at} has unknown field ${JSON.stringify(key)}`);
}

function str(value: unknown, at: string): string {
  if (typeof value !== "string" || value.trim().length === 0) throw new Error(`${at} must be a non-empty string`);
  return value;
}

function arr(value: unknown, at: string): readonly unknown[] {
  if (!Array.isArray(value)) throw new Error(`${at} must be an array`);
  return value;
}
