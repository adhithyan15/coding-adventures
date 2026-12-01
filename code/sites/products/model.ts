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
 * Repository-dependent claims (do these paths exist?  is `Live` backed by a
 * deployed URL?) live in claims.ts, because they need the file system.
 */

/** Status values, strongest first (PF00 §2.1). */
export const STATUSES = ["Live", "Ready", "Prototype", "Research", "Spec"] as const;
export type Status = (typeof STATUSES)[number];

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

/** The demo kinds a page may advertise (PF00 §5.2). */
export const DEMO_KINDS = ["live", "recording", "commands", "playground"] as const;
export type DemoKind = (typeof DEMO_KINDS)[number];

/** The seven product lines (PF00 §2.2), in catalog order. */
export const LINES = [
  { id: "developer-infrastructure", name: "Developer Infrastructure" },
  { id: "trust-security", name: "Trust & Security" },
  { id: "languages-compilers", name: "Languages & Compilers" },
  { id: "interfaces-apps", name: "Interfaces & Apps" },
  { id: "systems-data", name: "Systems & Data" },
  { id: "machines", name: "Machines" },
  { id: "learn", name: "Learn" },
] as const;
export type LineId = (typeof LINES)[number]["id"];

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
  /** Commands are recorded by hand until CI runs them (PF00 §5.4 gate 6). */
  readonly mode: "manual";
  readonly recorded: string;
}

export interface TimelineEntry {
  readonly pr: number;
  readonly date: string;
  readonly note: string;
}

export interface PostLink {
  readonly title: string;
  readonly href: string;
}

export interface ProductModel {
  readonly schemaVersion: 1;
  readonly slug: string;
  readonly name: string;
  readonly line: LineId;
  readonly status: Status;
  readonly asOf: { readonly sha: string; readonly date: string };
  readonly evidence: readonly Evidence[];
  readonly pitch: string;
  readonly why: readonly string[];
  readonly how: readonly string[];
  readonly demo: Demo;
  readonly commands: readonly Command[];
  readonly limitations: readonly string[];
  readonly timeline: readonly TimelineEntry[];
  readonly paths: readonly string[];
  readonly builtFrom: readonly string[];
  readonly usedBy: readonly string[];
  readonly posts: readonly PostLink[];
}

const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;
const SHA = /^[0-9a-f]{7,40}$/;
const DATE = /^\d{4}-\d{2}-\d{2}$/;
/** Repository-relative path: portable segments, no traversal, no absolute root. */
const REPO_PATH = /^(?!\/)(?!.*(?:^|\/)\.\.?(?:\/|$))[A-Za-z0-9._@+-]+(?:\/[A-Za-z0-9._@+-]+)*\/?$/;

/** Parse and validate one product record; `where` names it in errors. */
export function parseProductModel(raw: unknown, where = "product"): ProductModel {
  const o = obj(raw, where);
  exactKeys(o, [
    "schemaVersion", "slug", "name", "line", "status", "asOf", "evidence", "pitch", "why",
    "how", "demo", "commands", "limitations", "timeline", "paths", "builtFrom", "usedBy", "posts",
  ], where);
  if (o.schemaVersion !== 1) throw new Error(`${where}: schemaVersion must be 1`);
  const slug = str(o.slug, `${where}.slug`);
  if (!SLUG.test(slug)) throw new Error(`${where}.slug must be lowercase words joined by dashes`);
  const line = oneOf(o.line, LINES.map(item => item.id), `${where}.line`);
  const status = oneOf(o.status, STATUSES, `${where}.status`);
  const asOf = obj(o.asOf, `${where}.asOf`);
  exactKeys(asOf, ["sha", "date"], `${where}.asOf`);
  const sha = str(asOf.sha, `${where}.asOf.sha`);
  const asOfDate = str(asOf.date, `${where}.asOf.date`);
  if (!SHA.test(sha)) throw new Error(`${where}.asOf.sha must be 7-40 lowercase hex characters`);
  if (!DATE.test(asOfDate)) throw new Error(`${where}.asOf.date must be YYYY-MM-DD`);

  const evidence = arr(o.evidence, `${where}.evidence`).map((item, i) => {
    const at = `${where}.evidence[${i}]`;
    const e = obj(item, at);
    exactKeys(e, ["badge", "path", "note"], at);
    return {
      badge: oneOf(e.badge, BADGES, `${at}.badge`),
      path: repoPath(e.path, `${at}.path`),
      note: str(e.note, `${at}.note`),
    };
  });
  if (evidence.length === 0) throw new Error(`${where}.evidence must name at least one badge`);

  const demoRaw = obj(o.demo, `${where}.demo`);
  exactKeys(demoRaw, ["kind", "href", "label"], `${where}.demo`);
  const demo: Demo = {
    kind: oneOf(demoRaw.kind, DEMO_KINDS, `${where}.demo.kind`),
    href: href(demoRaw.href, `${where}.demo.href`),
    label: str(demoRaw.label, `${where}.demo.label`),
  };

  const commands = arr(o.commands, `${where}.commands`).map((item, i) => {
    const at = `${where}.commands[${i}]`;
    const c = obj(item, at);
    exactKeys(c, ["cmd", "expected", "mode", "recorded"], at);
    const recorded = str(c.recorded, `${at}.recorded`);
    if (!DATE.test(recorded)) throw new Error(`${at}.recorded must be YYYY-MM-DD`);
    return {
      cmd: str(c.cmd, `${at}.cmd`),
      expected: str(c.expected, `${at}.expected`),
      mode: oneOf(c.mode, ["manual"] as const, `${at}.mode`),
      recorded,
    };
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

  const posts = arr(o.posts, `${where}.posts`).map((item, i) => {
    const at = `${where}.posts[${i}]`;
    const p = obj(item, at);
    exactKeys(p, ["title", "href"], at);
    return { title: str(p.title, `${at}.title`), href: href(p.href, `${at}.href`) };
  });

  return {
    schemaVersion: 1,
    slug,
    name: str(o.name, `${where}.name`),
    line,
    status,
    asOf: { sha, date: asOfDate },
    evidence,
    pitch: str(o.pitch, `${where}.pitch`),
    why: strings(o.why, `${where}.why`, 1),
    how: strings(o.how, `${where}.how`, 1),
    demo,
    commands,
    limitations,
    timeline,
    paths: arr(o.paths, `${where}.paths`).map((p, i) => repoPath(p, `${where}.paths[${i}]`)),
    builtFrom: strings(o.builtFrom, `${where}.builtFrom`),
    usedBy: strings(o.usedBy, `${where}.usedBy`),
    posts,
  };
}

// ─── small validators ───────────────────────────────────────────────────

function obj(value: unknown, at: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`${at} must be an object`);
  }
  return value as Record<string, unknown>;
}

function exactKeys(value: Record<string, unknown>, keys: readonly string[], at: string): void {
  for (const key of keys) {
    if (!(key in value)) throw new Error(`${at} is missing required field ${JSON.stringify(key)}`);
  }
  for (const key of Object.keys(value)) {
    if (!keys.includes(key)) throw new Error(`${at} has unknown field ${JSON.stringify(key)}`);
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
