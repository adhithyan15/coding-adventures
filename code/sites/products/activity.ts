/**
 * activity.ts — load and validate the "Now building" feed (PF-019).
 *
 * Two optional files sit beside portfolio-stats.json in `code/sites/data`:
 *
 *   portfolio-activity.json   written by `code/scripts/portfolio_activity.py`
 *                             from git history at one commit (no network).
 *   open-prs.json             written by the deploy workflow from
 *                             `gh pr list --state open`, wrapped with a
 *                             timestamp: `{ "generatedAt": ..., "prs": [...] }`.
 *
 * Both are optional: a build without them (a pull-request build, a fresh
 * checkout) still succeeds and says on the page that the feed is generated at
 * deploy time.  Both are untrusted input, so each field is validated here, the
 * open-PR titles and branch prefixes are only ever rendered as escaped text,
 * and every string goes through the privacy deny-list in verify.ts.
 */

import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { lintText } from "./claims.ts";

export interface FeedId {
  readonly id: string;
  /** Repository path of the spec or backlog file the ID resolved to, or null (plain text). */
  readonly path: string | null;
}

export interface FeedItem {
  readonly pr: number | null;
  readonly title: string;
  readonly date: string;
  readonly ids: readonly FeedId[];
  readonly products: readonly string[];
  readonly line: string | null;
}

export interface InProgress {
  readonly id: string;
  readonly file: string;
  readonly status: string;
  readonly text: string;
}

export interface FeedLesson {
  readonly file: string;
  readonly title: string;
  readonly category: string;
  readonly date: string;
  readonly pr: number | null;
  readonly change: { readonly files: number; readonly kinds: readonly string[]; readonly text: string; readonly withChange: boolean };
  readonly appliedLater: readonly number[];
}

export interface Activity {
  readonly asOf: string;
  readonly asOfDate: string;
  readonly windowDays: number;
  readonly summary: { readonly pullRequests: number; readonly botPullRequests: number; readonly withheldTitles: number; readonly products: number };
  readonly items: readonly FeedItem[];
  readonly bots: { readonly label: string; readonly count: number; readonly prs: readonly number[] };
  readonly inProgress: readonly InProgress[];
  readonly lessons: {
    readonly added: number;
    readonly withChange: number;
    readonly sharePercent: number;
    readonly laterCitations: number;
    readonly items: readonly FeedLesson[];
  };
}

export interface OpenPr {
  readonly number: number;
  readonly title: string;
  /** The text before the first `/` of the head branch (for example `codex`), or null. Never the full name. */
  readonly branchPrefix: string | null;
  readonly updatedAt: string;
}

export interface OpenPrs {
  readonly generatedAt: string;
  readonly prs: readonly OpenPr[];
  /** How many titles were replaced by the placeholder (hostile or failing the privacy lint). */
  readonly withheldTitles: number;
}

/** Shown in place of an open-PR title that cannot be published safely. */
export const OPEN_PR_PLACEHOLDER = "[withheld by the privacy lint]";

/** What the renderer is given: either part may be absent. */
export interface ActivityContext {
  readonly data: Activity | null;
  readonly openPrs: OpenPrs | null;
}

export const NO_ACTIVITY: ActivityContext = { data: null, openPrs: null };

const SHA = /^[0-9a-f]{40}$/;
const DATE = /^\d{4}-\d{2}-\d{2}$/;
const TIMESTAMP = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?Z$/;
export const REPO_PATH = /^(?!\/)(?!.*(?:^|\/)\.\.?(?:\/|$))[A-Za-z0-9._@+-]+(?:\/[A-Za-z0-9._@+-]+)*$/;
const FILE = /^[A-Za-z0-9][A-Za-z0-9._-]*$/;
const PREFIX = /^[a-z0-9][a-z0-9-]{0,19}$/;
const MAX_TEXT = 400;

export function loadActivity(dir: string, wordlist: readonly string[] = []): ActivityContext {
  const feed = resolve(dir, "portfolio-activity.json");
  const open = resolve(dir, "open-prs.json");
  return {
    data: existsSync(feed) ? parseActivity(JSON.parse(readFileSync(feed, "utf8"))) : null,
    openPrs: existsSync(open) ? parseOpenPrs(JSON.parse(readFileSync(open, "utf8")), wordlist) : null,
  };
}

export function parseActivity(raw: unknown): Activity {
  const o = obj(raw, "activity");
  if (o.schemaVersion !== 1) throw new Error("activity: schemaVersion must be 1");
  const asOf = str(o.asOf, "activity.asOf");
  if (!SHA.test(asOf)) throw new Error("activity.asOf must be a 40-hex sha");
  const summary = obj(o.summary, "activity.summary");
  const lessons = obj(o.lessons, "activity.lessons");
  const bots = obj(o.bots, "activity.bots");
  return {
    asOf,
    asOfDate: date(o.asOfDate, "activity.asOfDate"),
    windowDays: nat(o.windowDays, "activity.windowDays"),
    summary: {
      pullRequests: nat(summary.pullRequests, "summary.pullRequests"),
      botPullRequests: nat(summary.botPullRequests, "summary.botPullRequests"),
      withheldTitles: nat(summary.withheldTitles, "summary.withheldTitles"),
      products: nat(summary.products, "summary.products"),
    },
    items: arr(o.items, "activity.items").map((item, i) => {
      const at = `activity.items[${i}]`;
      const f = obj(item, at);
      return {
        pr: f.pr === null ? null : nat(f.pr, `${at}.pr`),
        title: text(f.title, `${at}.title`),
        date: date(f.date, `${at}.date`),
        ids: arr(f.ids, `${at}.ids`).map((id, j) => {
          const g = obj(id, `${at}.ids[${j}]`);
          return { id: text(g.id, `${at}.ids[${j}].id`), path: g.path === null ? null : repoPath(g.path, `${at}.ids[${j}].path`) };
        }),
        products: arr(f.products, `${at}.products`).map((p, j) => slug(p, `${at}.products[${j}]`)),
        line: f.line === null ? null : text(f.line, `${at}.line`),
      };
    }),
    bots: {
      label: text(bots.label, "bots.label"),
      count: nat(bots.count, "bots.count"),
      prs: arr(bots.prs, "bots.prs").map((n, i) => nat(n, `bots.prs[${i}]`)),
    },
    inProgress: arr(o.inProgress, "activity.inProgress").map((row, i) => {
      const at = `activity.inProgress[${i}]`;
      const r = obj(row, at);
      return { id: text(r.id, `${at}.id`), file: repoPath(r.file, `${at}.file`), status: text(r.status, `${at}.status`), text: text(r.text, `${at}.text`) };
    }),
    lessons: {
      added: nat(lessons.added, "lessons.added"),
      withChange: nat(lessons.withChange, "lessons.withChange"),
      sharePercent: nat(lessons.sharePercent, "lessons.sharePercent"),
      laterCitations: nat(lessons.laterCitations, "lessons.laterCitations"),
      items: arr(lessons.items, "lessons.items").map((item, i) => {
        const at = `lessons.items[${i}]`;
        const l = obj(item, at);
        const change = obj(l.change, `${at}.change`);
        const file = str(l.file, `${at}.file`);
        if (!FILE.test(file)) throw new Error(`${at}.file is not a lesson file name`);
        return {
          file,
          title: text(l.title, `${at}.title`),
          category: text(l.category, `${at}.category`),
          date: date(l.date, `${at}.date`),
          pr: l.pr === null ? null : nat(l.pr, `${at}.pr`),
          change: {
            files: nat(change.files, `${at}.change.files`),
            kinds: arr(change.kinds, `${at}.change.kinds`).map((k, j) => text(k, `${at}.change.kinds[${j}]`)),
            text: typeof change.text === "string" && change.text.length <= MAX_TEXT ? change.text : bad(`${at}.change.text`),
            withChange: change.withChange === true || change.withChange === false ? change.withChange : bad(`${at}.change.withChange`),
          },
          appliedLater: arr(l.appliedLater, `${at}.appliedLater`).map((n, j) => nat(n, `${at}.appliedLater[${j}]`)),
        };
      }),
    },
  };
}

/**
 * Validate the open-PR snapshot.  Accepts the raw `gh pr list --json` shape
 * (`headRefName`) and keeps only the branch prefix, so a full branch name is
 * never published.
 *
 * Titles are written by outside contributors, so the feed must never be able
 * to block a deploy: a title that is not clean text, or that trips the privacy
 * lint (e-mail, home path, private wordlist), is replaced by a placeholder and
 * counted rather than thrown on.  Structural problems (a bad timestamp or
 * number) still throw because those come from our own workflow, not from a PR.
 */
export function parseOpenPrs(raw: unknown, wordlist: readonly string[] = []): OpenPrs {
  const o = obj(raw, "open-prs");
  const generatedAt = str(o.generatedAt, "open-prs.generatedAt");
  if (!TIMESTAMP.test(generatedAt)) throw new Error("open-prs.generatedAt must be a UTC timestamp like 2026-12-01T00:00:00Z");
  let withheldTitles = 0;
  const prs = arr(o.prs, "open-prs.prs").map((item, i) => {
      const at = `open-prs.prs[${i}]`;
      const p = obj(item, at);
      const branch = typeof p.headRefName === "string" ? p.headRefName : "";
      const prefix = branch.includes("/") ? branch.split("/")[0]! : "";
      const updatedAt = str(p.updatedAt, `${at}.updatedAt`);
      if (!TIMESTAMP.test(updatedAt)) throw new Error(`${at}.updatedAt must be a UTC timestamp`);
      return {
        number: nat(p.number, `${at}.number`),
        title: safeTitle(p.title),
        branchPrefix: PREFIX.test(prefix) ? prefix : null,
        updatedAt,
      };
    }).sort((a, b) => b.updatedAt.localeCompare(a.updatedAt) || b.number - a.number);
  return { generatedAt, prs, withheldTitles };

  function safeTitle(value: unknown): string {
    if (isDisplayText(value) && lintText([value], "open-prs", wordlist).length === 0) return value;
    withheldTitles += 1;
    return OPEN_PR_PLACEHOLDER;
  }
}

/** Every string that will be published, for the privacy deny-list. */
export function activityStrings(context: ActivityContext): string[] {
  const out: string[] = [];
  const { data, openPrs } = context;
  if (data !== null) {
    for (const item of data.items) out.push(item.title, ...item.ids.map(i => i.id));
    for (const row of data.inProgress) out.push(row.id, row.status, row.text);
    for (const lesson of data.lessons.items) out.push(lesson.title, lesson.category, lesson.change.text);
  }
  if (openPrs !== null) for (const pr of openPrs.prs) out.push(pr.title, pr.branchPrefix ?? "");
  return out;
}

/** The newest `limit` items that belong to a product. */
export function recentFor(data: Activity, slugName: string, limit: number): FeedItem[] {
  return data.items.filter(item => item.products.includes(slugName)).slice(0, limit);
}

// ─── validators ─────────────────────────────────────────────────────────

function bad(at: string): never {
  throw new Error(`activity: ${at} is invalid`);
}

function obj(value: unknown, at: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new Error(`${at} must be an object`);
  return value as Record<string, unknown>;
}

function arr(value: unknown, at: string): readonly unknown[] {
  if (!Array.isArray(value)) throw new Error(`${at} must be an array`);
  return value;
}

function str(value: unknown, at: string): string {
  if (typeof value !== "string" || value.length === 0) throw new Error(`${at} must be a non-empty string`);
  return value;
}

/** Display text: non-empty, bounded, and free of control characters. */
function text(value: unknown, at: string): string {
  const s = str(value, at);
  if (!isDisplayText(s)) throw new Error(`${at} must be short text without control characters`);
  return s;
}

/**
 * Non-empty, bounded, and free of C0/DEL controls and Unicode format
 * characters (\p{Cf}: bidi overrides, zero-width joiners, BOM).  The latter
 * let a title visually reorder or hide text without being "printable".
 */
function isDisplayText(value: unknown): value is string {
  // eslint-disable-next-line no-control-regex
  return typeof value === "string" && value.length > 0 && value.length <= MAX_TEXT && !/[\u0000-\u001f\u007f\p{Cf}]/u.test(value);
}

/**
 * A non-negative safe integer.  "Safe" (at most 2^53 - 1) also bounds how many
 * characters the number prints in, which the page's size bound relies on.
 */
function nat(value: unknown, at: string): number {
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0) throw new Error(`${at} must be a non-negative integer`);
  return value;
}

function date(value: unknown, at: string): string {
  const s = str(value, at);
  if (!DATE.test(s)) throw new Error(`${at} must be YYYY-MM-DD`);
  return s;
}

function slug(value: unknown, at: string): string {
  const s = str(value, at);
  if (!/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(s)) throw new Error(`${at} must be a product slug`);
  return s;
}

function repoPath(value: unknown, at: string): string {
  const s = str(value, at);
  if (!REPO_PATH.test(s)) throw new Error(`${at} must be a portable repository-relative path`);
  return s;
}
