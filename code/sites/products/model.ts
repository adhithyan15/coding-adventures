/**
 * model.ts — the declarative product-page model (`data/<slug>.product`).
 *
 * A product file is plain JSON, validated here with no dependencies.  The
 * parser is deliberately strict and fail-closed: a typo in a status or badge,
 * a missing limitations list on a product that is not `Live`, or a link that
 * could escape the site all stop the build rather than publishing a claim
 * nobody checked.
 *
 * The vocabulary below is the closed set from PF00 §2.1.  Every page uses the
 * same words so a reader can compare products at a glance:
 *
 *   status   one per product: how far along it is.
 *   badges   any number per product, each pointing at a path as proof.
 *
 * The field set, vocabularies and types follow PF01 (code/specs/PF01-product-data-format.md)
 * exactly: unknown or missing fields are errors.
 *
 * Repository-dependent claims (do these paths exist?  is `Live` backed by a
 * deployed URL?) live in claims.ts, because they need the file system.
 */

import { parseDocs, type DocEntry } from "./docs-model.ts";

/** Status values, strongest first (PF00 §2.1). */
export const STATUSES = ["Live", "Ready", "Prototype", "Research", "Spec"] as const;
export type Status = (typeof STATUSES)[number];

/** One-line meanings of the statuses, from the PF00 §2.1 vocabulary; the catalog's status key shows them. */
export const STATUS_MEANINGS: Readonly<Record<Status, string>> = {
  Live: "A deployed page or app, or a tagged release, that anyone can run now.",
  Ready: "Works end to end and is tested in CI, but is not packaged or published.",
  Prototype: "The core works, with documented gaps.",
  Research: "Experiments with recorded results, including negative ones.",
  Spec: "Design only.",
};

/** Evidence badges (PF00 §2.1). */
export const BADGES = [
  "Tested",
  "Conformance",
  "Cross-language",
  "Cross-backend",
  "Property/Fuzz",
  "Kernel-checked",
  "Mirror",
  "Planned",
] as const;
export type Badge = (typeof BADGES)[number];

/** The demo kinds a page may advertise (PF01 §2). */
export const DEMO_KINDS = ["app", "page", "video", "none"] as const;
export type DemoKind = (typeof DEMO_KINDS)[number];

/**
 * The seven product lines (PF00 §2.2, PF01 §3), in catalog order, with the
 * products PF00 lists for each. `planned` entries are plain text until a
 * product page exists; those that have a page are filtered out at render time.
 */
export const LINES = [
  { name: "Developer Infrastructure", planned: ["build-tool", "kiln", "forme", "cli-builder", "polyglot-testing", "scaffold-generator", "release-pipeline"] },
  { name: "Trust & Security", planned: ["warrant", "proof-kernel", "capability-security", "adjudication", "vault-pm", "tls-x509", "crypto-primitives", "vos"] },
  { name: "Languages & Compilers", planned: ["grammar-engine", "lattice", "twig", "nib", "lang-platform", "semantic-ir", "closurec", "wasm-runtime", "historical-languages", "cas", "js-engine"] },
  { name: "Interfaces & Apps", planned: ["mosaic", "trestle", "engram", "journal", "visicalc", "venture", "mermaid", "documents", "paint-text-fonts", "barcodes"] },
  { name: "Systems & Data", planned: ["database", "sql", "mini-redis", "compression", "conduit", "unix-tools-irc", "chief-of-staff", "board-vm", "smart-home"] },
  { name: "Machines", planned: ["build-a-computer", "vintage-cpus", "nibble-cpu", "spice", "silicon", "gpu-matrix", "neural"] },
  { name: "Learn", planned: ["Human-language curriculum", "Books", "visualizers", "code/learning"] },
] as const;
export type LineName = (typeof LINES)[number]["name"];

/** Anchor id for a line name, e.g. "Trust & Security" -> "trust-security". */
export function lineId(name: string): string {
  return name.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
}

/**
 * The measurement snapshot the seed pages' numbers come from (PF00 Appendix A).
 *
 * A record can say when its own numbers were last checked with the optional
 * `measuredAt` field (PF01 section 9).  A record without one was written
 * against this site-wide snapshot, so this is its fallback stamp:
 *
 *   record has measuredAt?   stamp shown on the page
 *   ----------------------   -------------------------------------------
 *   yes                      its own { sha, date }
 *   no                       MEASURED_AT, the seed snapshot below
 *
 * Without the per-record field every page claimed the seed date, including
 * pages written two weeks after it, which understated how fresh they were.
 */
export const MEASURED_AT = { sha: "c4b6c10cded", date: "2026-11-30" } as const;

/** When a record's numbers were last checked: a commit on main and its date. */
export interface MeasuredAt {
  readonly sha: string;
  readonly date: string;
}

export interface Evidence {
  readonly badge: Badge;
  readonly path: string;
  readonly note: string;
}

export interface Demo {
  readonly kind: DemoKind;
  readonly href: string;
  readonly label: string;
}

export interface Command {
  readonly cmd: string;
  readonly expected: string;
}

export interface TimelineEntry {
  readonly pr: number;
  readonly date: string;
  readonly note: string;
}

/** Plain authored copy; presentation cannot smuggle HTML or bypass claims lint. */
export interface ProductShowcase {
  readonly eyebrow: string;
  readonly headline: string;
  readonly summary: string;
  readonly benefits: readonly { readonly title: string; readonly body: string }[];
  readonly workflow: readonly { readonly title: string; readonly body: string }[];
}

/**
 * One reproducible screenshot (PF01 §7).  `src` is a repository path under
 * {@link SCREENSHOT_ROOT}; `commit` and `command` are the recipe that
 * regenerates the picture, so a screenshot is evidence, not decoration.
 */
export interface Screenshot {
  readonly src: string;
  readonly alt: string;
  readonly caption: string;
  /** Intrinsic pixel size, so the page reserves space before the image loads. */
  readonly width: number;
  readonly height: number;
  readonly commit: string;
  readonly command: string;
}

export interface ProductModel {
  readonly slug: string;
  readonly name: string;
  readonly line: LineName;
  readonly status: Status;
  readonly evidence: readonly Evidence[];
  readonly pitch: string;
  readonly why: string;
  readonly how: readonly string[];
  readonly demo: Demo;
  readonly commands: readonly Command[];
  readonly limitations: readonly string[];
  readonly timeline: readonly TimelineEntry[];
  readonly paths: readonly string[];
  readonly builtFrom: readonly string[];
  readonly usedBy: readonly string[];
  /** Blog post identifiers, e.g. `2026-05-12-why-forme`. */
  readonly posts: readonly string[];
  /** Optional documentation pages (PF-021); rendered at /products/<slug>/docs/. */
  readonly docs: readonly DocEntry[];
  readonly showcase?: ProductShowcase;
  /** Optional reproducible screenshots (PF01 §7); copied with content hashes by Forme's asset stages. */
  readonly screenshots: readonly Screenshot[];
  /** The record's own "as of" stamp (PF01 section 9), or MEASURED_AT when it has none. */
  readonly measuredAt: MeasuredAt;
}

/** Where screenshots live: the Forme storage root (`data`) plus `screenshots/<slug>/`. */
export const DATA_ROOT = "code/sites/products/data";
export const SCREENSHOT_ROOT = `${DATA_ROOT}/screenshots`;
/** Raster and vector formats a page may embed; nothing that can carry script is allowed through `<img>`-less paths. */
export const SCREENSHOT_EXTENSIONS = [".png", ".svg", ".jpg", ".jpeg"] as const;
const COMMIT = /^[0-9a-f]{7,40}$/;

const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const POST_ID = /^[A-Za-z0-9][A-Za-z0-9._-]*$/;
const DATE = /^\d{4}-\d{2}-\d{2}$/;
/** Repository-relative path: portable segments, no traversal, no absolute root. */
const REPO_PATH = /^(?!\/)(?!.*(?:^|\/)\.\.?(?:\/|$))[A-Za-z0-9._@+-]+(?:\/[A-Za-z0-9._@+-]+)*$/;

/** Parse and validate one product record; `where` names it in errors. */
export function parseProductModel(raw: unknown, where = "product"): ProductModel {
  const o = obj(raw, where);
  exactKeys(o, [
    "slug", "name", "line", "status", "evidence", "pitch", "why", "how", "demo",
    "commands", "limitations", "timeline", "paths", "builtFrom", "usedBy", "posts",
  ], where, ["docs", "showcase", "screenshots", "measuredAt"]);
  const slug = slugField(o.slug, `${where}.slug`);
  const line = oneOf(o.line, LINES.map(item => item.name), `${where}.line`);
  const status = oneOf(o.status, STATUSES, `${where}.status`);

  const evidence = arr(o.evidence, `${where}.evidence`).map((item, i) => {
    const at = `${where}.evidence[${i}]`;
    const e = obj(item, at);
    exactKeys(e, ["badge", "path", "note"], at);
    return {
      badge: oneOf(e.badge, BADGES, `${at}.badge`),
      path: repoPath(e.path, `${at}.path`),
      note: noStatToken(str(e.note, `${at}.note`), `${at}.note`),
    };
  });

  const demoRaw = obj(o.demo, `${where}.demo`);
  exactKeys(demoRaw, ["kind", "href", "label"], `${where}.demo`);
  const kind = oneOf(demoRaw.kind, DEMO_KINDS, `${where}.demo.kind`);
  const demo: Demo = kind === "none"
    ? { kind, href: "", label: "" }
    : {
      kind,
      href: href(demoRaw.href, `${where}.demo.href`),
      label: str(demoRaw.label, `${where}.demo.label`),
    };
  if (kind === "none" && (demoRaw.href !== "" || demoRaw.label !== "")) {
    throw new Error(`${where}.demo with kind none must have empty href and label`);
  }

  const commands = arr(o.commands, `${where}.commands`).map((item, i) => {
    const at = `${where}.commands[${i}]`;
    const c = obj(item, at);
    exactKeys(c, ["cmd", "expected"], at);
    if (typeof c.expected !== "string") throw new Error(`${at}.expected must be a string`);
    return { cmd: str(c.cmd, `${at}.cmd`), expected: noStatToken(c.expected, `${at}.expected`) };
  });

  const limitations = strings(o.limitations, `${where}.limitations`);
  if (status !== "Live" && limitations.length === 0) {
    throw new Error(`${where}.limitations must be non-empty for status ${status} (anything below Live)`);
  }

  const timeline = arr(o.timeline, `${where}.timeline`).map((item, i) => {
    const at = `${where}.timeline[${i}]`;
    const t = obj(item, at);
    exactKeys(t, ["pr", "date", "note"], at);
    if (typeof t.pr !== "number" || !Number.isInteger(t.pr) || t.pr <= 0) {
      throw new Error(`${at}.pr must be a positive integer`);
    }
    const date = str(t.date, `${at}.date`);
    if (!DATE.test(date)) throw new Error(`${at}.date must be YYYY-MM-DD`);
    return { pr: t.pr, date, note: str(t.note, `${at}.note`) };
  });

  const posts = strings(o.posts, `${where}.posts`).map((id, i) => {
    if (!POST_ID.test(id)) throw new Error(`${where}.posts[${i}] must be a blog post identifier`);
    return id;
  });

  const paths = arr(o.paths, `${where}.paths`).map((p, i) => repoPath(p, `${where}.paths[${i}]`));
  if (paths.length === 0) throw new Error(`${where}.paths must be non-empty`);

  return {
    slug,
    name: str(o.name, `${where}.name`),
    line,
    status,
    evidence,
    pitch: noStatToken(str(o.pitch, `${where}.pitch`), `${where}.pitch`),
    why: noStatToken(str(o.why, `${where}.why`), `${where}.why`),
    how: strings(o.how, `${where}.how`, 1),
    demo,
    commands,
    limitations,
    timeline,
    paths,
    builtFrom: arr(o.builtFrom, `${where}.builtFrom`).map((p, i) => slugField(p, `${where}.builtFrom[${i}]`)),
    usedBy: arr(o.usedBy, `${where}.usedBy`).map((p, i) => slugField(p, `${where}.usedBy[${i}]`)),
    posts,
    docs: o.docs === undefined ? [] : parseDocs(o.docs, `${where}.docs`),
    ...(o.showcase === undefined ? {} : { showcase: parseShowcase(o.showcase, `${where}.showcase`) }),
    screenshots: o.screenshots === undefined ? [] : parseScreenshots(o.screenshots, slug, `${where}.screenshots`),
    measuredAt: o.measuredAt === undefined ? MEASURED_AT : parseMeasuredAt(o.measuredAt, `${where}.measuredAt`),
  };
}

/**
 * Validate the optional `measuredAt` stamp (PF01 section 9): exactly a short
 * or full lowercase commit id and a `YYYY-MM-DD` date.  A stamp older than
 * the seed snapshot would make a page look staler than the site default, so
 * it is refused; the date is compared as text, which orders ISO dates.
 */
function parseMeasuredAt(value: unknown, at: string): MeasuredAt {
  const o = obj(value, at);
  exactKeys(o, ["sha", "date"], at);
  const sha = str(o.sha, `${at}.sha`);
  if (!COMMIT.test(sha)) throw new Error(`${at}.sha must be 7 to 40 lowercase hex digits`);
  const date = str(o.date, `${at}.date`);
  if (!DATE.test(date)) throw new Error(`${at}.date must be YYYY-MM-DD`);
  if (date < MEASURED_AT.date) throw new Error(`${at}.date must not be earlier than the seed snapshot ${MEASURED_AT.date}`);
  return { sha, date };
}

/**
 * Validate the optional `screenshots` list (PF01 §7).  Every failure names the
 * entry and the rule, because a bad path here would otherwise reach Forme's
 * asset stages (or worse, the page) before anyone noticed.
 */
function parseScreenshots(value: unknown, slug: string, at: string): readonly Screenshot[] {
  const items = arr(value, at);
  if (items.length === 0) throw new Error(`${at} must not be empty; omit the field instead`);
  const seen = new Set<string>();
  return items.map((item, i) => {
    const here = `${at}[${i}]`;
    const s = obj(item, here);
    exactKeys(s, ["src", "alt", "caption", "width", "height", "commit", "command"], here);
    // repoPath already refuses absolute roots, backslashes and `..` segments.
    const src = repoPath(s.src, `${here}.src`);
    const directory = `${SCREENSHOT_ROOT}/${slug}/`;
    if (!src.startsWith(directory) || src.length === directory.length || src.slice(directory.length).includes("/")) {
      throw new Error(`${here}.src must be a file directly inside ${directory}`);
    }
    const lower = src.toLowerCase();
    if (!SCREENSHOT_EXTENSIONS.some(ext => lower.endsWith(ext))) {
      throw new Error(`${here}.src must end in ${SCREENSHOT_EXTENSIONS.join(", ")}`);
    }
    if (seen.has(src)) throw new Error(`${here}.src ${JSON.stringify(src)} is listed twice`);
    seen.add(src);
    const commit = str(s.commit, `${here}.commit`);
    if (!COMMIT.test(commit)) throw new Error(`${here}.commit must be 7 to 40 lowercase hex digits`);
    return {
      src,
      alt: str(s.alt, `${here}.alt`),
      caption: noStatToken(str(s.caption, `${here}.caption`), `${here}.caption`),
      width: pixels(s.width, `${here}.width`),
      height: pixels(s.height, `${here}.height`),
      commit,
      command: str(s.command, `${here}.command`),
    };
  });
}

function pixels(value: unknown, at: string): number {
  if (typeof value !== "number" || !Number.isInteger(value) || value <= 0 || value > 20000) {
    throw new Error(`${at} must be a positive integer pixel count`);
  }
  return value;
}

/** A lowercase dashed slug (PF01 §2). */
function slugField(value: unknown, at: string): string {
  const slug = str(value, at);
  if (!SLUG.test(slug)) throw new Error(`${at} must be lowercase words joined by dashes`);
  return slug;
}

/**
 * PF01 §5 lets strings carry `{{stat:key}}` tokens that the build substitutes
 * from portfolio-stats.json. That file does not exist yet, so the site refuses
 * a token rather than publishing it verbatim.
 */
function noStatToken(value: string, at: string): string {
  if (value.includes("{{stat:")) throw new Error(`${at}: stat tokens are not supported until portfolio-stats.json exists`);
  return value;
}

// ─── small validators ───────────────────────────────────────────────────

function obj(value: unknown, at: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`${at} must be an object`);
  }
  return value as Record<string, unknown>;
}

function exactKeys(value: Record<string, unknown>, keys: readonly string[], at: string, optional: readonly string[] = []): void {
  for (const key of keys) {
    if (!(key in value)) throw new Error(`${at} is missing required field ${JSON.stringify(key)}`);
  }
  for (const key of Object.keys(value)) {
    if (!keys.includes(key) && !optional.includes(key)) throw new Error(`${at} has unknown field ${JSON.stringify(key)}`);
  }
}

function str(value: unknown, at: string): string {
  if (typeof value !== "string" || value.trim().length === 0) {
    throw new Error(`${at} must be a non-empty string`);
  }
  return value;
}

function arr(value: unknown, at: string): readonly unknown[] {
  if (!Array.isArray(value)) throw new Error(`${at} must be an array`);
  return value;
}

function parseShowcase(value: unknown, at: string): ProductShowcase {
  const o = obj(value, at);
  exactKeys(o, ["eyebrow", "headline", "summary", "benefits", "workflow"], at);
  const text = (value: unknown, name: string) => noStatToken(str(value, name), name);
  const cards = (value: unknown, name: string) => {
    const items = arr(value, name);
    if (items.length < 2 || items.length > 6) throw new Error(`${name} must have two to six entries`);
    return items.map((item, i) => {
      const where = `${name}[${i}]`;
      const card = obj(item, where);
      exactKeys(card, ["title", "body"], where);
      return { title: text(card.title, `${where}.title`), body: text(card.body, `${where}.body`) };
    });
  };
  return {
    eyebrow: text(o.eyebrow, `${at}.eyebrow`),
    headline: text(o.headline, `${at}.headline`),
    summary: text(o.summary, `${at}.summary`),
    benefits: cards(o.benefits, `${at}.benefits`),
    workflow: cards(o.workflow, `${at}.workflow`),
  };
}

function strings(value: unknown, at: string, min = 0): readonly string[] {
  const items = arr(value, at).map((item, i) => str(item, `${at}[${i}]`));
  if (items.length < min) throw new Error(`${at} must have at least ${min} entr${min === 1 ? "y" : "ies"}`);
  return items;
}

function oneOf<T extends string>(value: unknown, allowed: readonly T[], at: string): T {
  if (typeof value !== "string" || !(allowed as readonly string[]).includes(value)) {
    throw new Error(`${at} must be one of ${allowed.join(", ")}`);
  }
  return value as T;
}

function repoPath(value: unknown, at: string): string {
  const path = str(value, at);
  if (!REPO_PATH.test(path)) throw new Error(`${at} must be a portable repository-relative path`);
  return path;
}

/** Links are root-relative (`/coding-adventures/...`) or https; never `//host` or `javascript:`. */
function href(value: unknown, at: string): string {
  const link = str(value, at);
  const rootRelative = link.startsWith("/") && !link.startsWith("//") && !link.includes("\\");
  const https = /^https:\/\/[A-Za-z0-9.-]+(?:[/?#][^\s"'<>]*)?$/.test(link);
  if (!rootRelative && !https) throw new Error(`${at} must be a root-relative path or an https URL`);
  if (/[\s"'<>]/.test(link)) throw new Error(`${at} contains characters that are unsafe in a link`);
  return link;
}
