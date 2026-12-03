/**
 * packages-model.ts — the data behind the package pages (PF-020b, PF-020c).
 *
 * `code/sites/data/portfolio-packages.json` is written by
 * `code/scripts/portfolio_packages.py` from git objects at one commit: the
 * README text of every package, its manifests, the floor checks it can compute
 * from files, and the claim-ladder rung the release gate computes from its
 * assurance report.  Nothing here is typed by hand.  This module only loads the
 * file, validates the fields the pages read (a schema change stops the build
 * instead of publishing an empty page), and derives what needs the whole data
 * set: the "built from" and "used by" lists and the pending items.
 *
 * Check states are numbers in the file (0 met, 1 not met, 2 not computed yet)
 * and the sentence explaining a state is an index into one shared list, because
 * the same few sentences repeat thousands of times.
 */

import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { REPO_PATH } from "./activity.ts";
import { LINES, type ProductModel } from "./model.ts";

export const MET = 0;
export const NOT_MET = 1;
export const NOT_YET = 2;
export type CheckState = typeof MET | typeof NOT_MET | typeof NOT_YET;

/** The checks computed from files, in table order, with their VER31 section 5 names. */
export const STATIC_CHECKS: readonly { readonly id: string; readonly name: string; readonly short: string }[] = [
  { id: "tests", name: "Tests present", short: "Tests" },
  { id: "F4", name: "A recorded security review that still matches the code", short: "F4 review" },
  { id: "F5", name: "Fuzz and property evidence", short: "F5 fuzz" },
  { id: "F6", name: "Recorded benchmarks", short: "F6 bench" },
  { id: "F7", name: "README and CHANGELOG", short: "F7 docs" },
  { id: "F8", name: "Zero third-party runtime dependencies", short: "F8 deps" },
  { id: "F9", name: "Licence: manifest says MIT and the package has a LICENSE file", short: "F9 licence" },
  { id: "F10", name: "Assurance report, checked and fresh", short: "F10 report" },
];
/** The checks no job records yet; every lane shows them as not computed yet. */
export const PENDING_CHECKS: readonly { readonly id: string; readonly name: string }[] = [
  { id: "F1", name: "Tests pass" },
  { id: "F2", name: "Coverage at the repository bar" },
  { id: "F3", name: "Lint" },
  { id: "F11", name: "Version" },
  { id: "F12", name: "Supply chain" },
];

export interface Section {
  readonly md: string;
  readonly truncated: boolean;
}

export interface Rung {
  readonly tier?: string | null;
  readonly verdict?: string | null;
  readonly claims?: number | null;
  readonly report?: string | null;
  readonly why?: string | null;
  /** True when the rung is a lane's, read from the parent package's report. */
  readonly lane?: boolean;
}

export interface Lane {
  readonly lane: string;
  readonly dir: string;
  readonly manifestName?: string;
  readonly version?: string;
  readonly licence?: string;
  readonly manifestProblem?: string;
  readonly thirdParty?: readonly string[];
  readonly local?: readonly string[];
  readonly unresolvedLocal?: readonly string[];
  readonly floor: Readonly<Record<string, readonly [number, number]>>;
  readonly rung?: Rung;
  /** Local dependencies, leaf to root (directory names in this lane). */
  readonly fromSource?: readonly string[];
  readonly cycle?: boolean;
  readonly registry?: { readonly version: string; readonly url: string; readonly provenance?: string };
}

export interface DocFile {
  readonly path: string;
  readonly title: string;
  readonly summary: string;
}

export interface BacklogRow {
  readonly id: string;
  readonly file: string;
  readonly line: string;
  readonly text: string;
}

export interface PackageEntry {
  readonly slug: string;
  readonly what: string;
  readonly whatFrom: string | null;
  readonly install?: Section;
  readonly usage?: Section;
  readonly limitations?: Section;
  readonly readmeSections: Readonly<Record<string, readonly string[]>>;
  readonly docs: readonly DocFile[];
  readonly specs: readonly string[];
  readonly backlog: readonly BacklogRow[];
  readonly backlogTotal: number;
  readonly missingLanes: readonly string[];
  readonly lanes: readonly Lane[];
}

export interface PackagesData {
  readonly schemaVersion: number;
  readonly commit: string;
  readonly commitDate: string;
  readonly hostLanes: readonly string[];
  readonly projectDirs: readonly string[];
  readonly details: readonly string[];
  readonly rootLicence: boolean;
  readonly directories: number;
  readonly packages: readonly PackageEntry[];
}

/** The data plus the cross-package views every page needs. */
export interface PackagesIndex {
  readonly data: PackagesData;
  readonly bySlug: ReadonlyMap<string, PackageEntry>;
  /** package -> in-repo packages it needs (union over lanes), sorted. */
  readonly builtFrom: ReadonlyMap<string, readonly string[]>;
  /** package -> in-repo packages that need it, sorted. */
  readonly usedBy: ReadonlyMap<string, readonly string[]>;
  /** package -> product slugs whose `paths` name it, sorted. */
  readonly products: ReadonlyMap<string, readonly string[]>;
}

const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/;

export function loadPackages(dir: string): unknown {
  return JSON.parse(readFileSync(resolve(dir, "portfolio-packages.json"), "utf8"));
}

function fail(message: string): never {
  throw new Error(`portfolio packages: ${message}`);
}

const HTTPS_URL = /^https:\/\/[A-Za-z0-9.-]+\/[^\s"'<>]*$/;

function path(value: unknown, at: string): void {
  if (typeof value !== "string" || !REPO_PATH.test(value)) fail(`${at} must be a portable repository-relative path`);
}

function url(value: unknown, at: string): void {
  if (typeof value !== "string" || !HTTPS_URL.test(value)) fail(`${at} must be an https URL`);
}

/** Check the fields the pages read; everything else is passed through unread. */
export function parsePackages(raw: unknown): PackagesData {
  const data = raw as PackagesData;
  if (data?.schemaVersion !== 1) fail("schemaVersion must be 1");
  if (typeof data.commit !== "string" || !/^[0-9a-f]{40}$/.test(data.commit)) fail("commit must be a 40-hex sha");
  if (!Array.isArray(data.hostLanes) || !Array.isArray(data.details) || !Array.isArray(data.packages)) fail("hostLanes, details and packages must be arrays");
  const seen = new Set<string>();
  for (const pkg of data.packages) {
    if (typeof pkg.slug !== "string" || !SLUG.test(pkg.slug)) fail(`bad package slug ${JSON.stringify(pkg.slug)}`);
    if (seen.has(pkg.slug)) fail(`duplicate package ${pkg.slug}`);
    seen.add(pkg.slug);
    if (typeof pkg.what !== "string" || !Array.isArray(pkg.lanes) || pkg.lanes.length === 0) fail(`${pkg.slug}: what and lanes are required`);
    // These strings become hrefs and link text on the public pages, so they
    // face the same strict shapes as the activity and wayback models.
    if (pkg.whatFrom !== null && pkg.whatFrom !== undefined) path(pkg.whatFrom, `${pkg.slug}.whatFrom`);
    (pkg.docs ?? []).forEach((d: DocFile, i: number) => path(d.path, `${pkg.slug}.docs[${i}].path`));
    (pkg.specs ?? []).forEach((s: string, i: number) => path(s, `${pkg.slug}.specs[${i}]`));
    (pkg.backlog ?? []).forEach((r: BacklogRow, i: number) => {
      path(r.file, `${pkg.slug}.backlog[${i}].file`);
      if (!/^[1-9][0-9]*$/.test(String(r.line))) fail(`${pkg.slug}.backlog[${i}].line must be a positive integer`);
    });
    for (const lane of pkg.lanes) {
      if (lane.rung?.report !== undefined && lane.rung.report !== null) path(lane.rung.report, `${pkg.slug}/${lane.lane}.rung.report`);
      if (lane.registry !== undefined) {
        url(lane.registry.url, `${pkg.slug}/${lane.lane}.registry.url`);
        if (lane.registry.provenance !== undefined) url(lane.registry.provenance, `${pkg.slug}/${lane.lane}.registry.provenance`);
      }
      for (const [id, cell] of Object.entries(lane.floor ?? {}) as [string, readonly number[]][]) {
        if (![0, 1, 2].includes(cell[0]) || !Number.isInteger(cell[1]) || cell[1] < 0 || cell[1] >= data.details.length) fail(`${pkg.slug}/${lane.lane}: bad ${id} cell`);
      }
    }
  }
  // Every package directory maps to exactly one page (PF-020b "done when").
  const mapped = data.packages.reduce((total, pkg) => total + pkg.lanes.length, 0);
  if (data.directories !== mapped) fail(`${data.directories} package directories but ${mapped} lane rows on pages`);
  return data;
}

/** Product slug -> package slugs named by the product's `code/packages/<lane>/<dir>` paths. */
export function productPackages(models: readonly ProductModel[], known: ReadonlySet<string>): Map<string, string[]> {
  const out = new Map<string, string[]>();
  for (const model of models) {
    const slugs = new Set<string>();
    for (const path of model.paths) {
      const match = /^code\/packages\/[^/]+\/([^/]+)/.exec(path);
      if (match === null) continue;
      const slug = match[1]!.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
      if (known.has(slug)) slugs.add(slug);
    }
    out.set(model.slug, [...slugs].sort());
  }
  return out;
}

/**
 * Index the data.  `only` limits it to a set of package slugs (the rollout
 * renders one product line first); dependency lists then keep only packages
 * that have a page, so no link dangles.
 */
export function indexPackages(data: PackagesData, models: readonly ProductModel[], only: ReadonlySet<string> | null): PackagesIndex {
  const all = new Set(data.packages.map(pkg => pkg.slug));
  const mapped = productPackages(models, all);
  const kept = only === null ? data.packages : data.packages.filter(pkg => only.has(pkg.slug));
  const keptSlugs = new Set(kept.map(pkg => pkg.slug));
  const builtFrom = new Map<string, string[]>();
  const usedBy = new Map<string, Set<string>>();
  for (const pkg of kept) {
    const needs = new Set<string>();
    for (const lane of pkg.lanes) for (const dep of lane.local ?? []) if (dep !== pkg.slug && keptSlugs.has(dep)) needs.add(dep);
    builtFrom.set(pkg.slug, [...needs].sort());
    for (const dep of needs) {
      if (!usedBy.has(dep)) usedBy.set(dep, new Set());
      usedBy.get(dep)!.add(pkg.slug);
    }
  }
  const products = new Map<string, string[]>();
  for (const [product, slugs] of mapped) {
    for (const slug of slugs) {
      if (!keptSlugs.has(slug)) continue;
      products.set(slug, [...(products.get(slug) ?? []), product].sort());
    }
  }
  return {
    data: { ...data, packages: kept },
    bySlug: new Map(kept.map(pkg => [pkg.slug, pkg])),
    builtFrom,
    usedBy: new Map([...usedBy].map(([slug, set]) => [slug, [...set].sort()])),
    products,
  };
}

/** Package slugs belonging to products of one line, for the staged rollout. */
export function slugsOfLine(line: string, models: readonly ProductModel[], data: PackagesData): Set<string> {
  if (!LINES.some(item => item.name === line)) fail(`unknown product line ${JSON.stringify(line)}`);
  const mapped = productPackages(models.filter(model => model.line === line), new Set(data.packages.map(pkg => pkg.slug)));
  return new Set([...mapped.values()].flat());
}

/** Label of a lane row: the lane, with the directory name when it differs from the page key. */
export function laneLabel(lane: Lane, slug: string): string {
  return lane.dir === slug ? lane.lane : `${lane.lane} (${lane.dir})`;
}

export interface Unmet {
  readonly check: string;
  readonly detail: string;
  readonly lanes: readonly string[];
}

/** Floor checks that are `not met`, grouped by check and explanation, lanes listed. */
export function unmetChecks(pkg: PackageEntry, details: readonly string[]): Unmet[] {
  const groups = new Map<string, string[]>();
  for (const lane of pkg.lanes) {
    for (const check of STATIC_CHECKS) {
      const cell = lane.floor[check.id];
      if (cell === undefined || cell[0] !== NOT_MET) continue;
      const key = `${check.id}\u0000${details[cell[1]]}`;
      groups.set(key, [...(groups.get(key) ?? []), laneLabel(lane, pkg.slug)]);
    }
  }
  const order = new Map(STATIC_CHECKS.map((check, i) => [check.id, i]));
  return [...groups].map(([key, lanes]) => {
    const [check, detail] = key.split("\u0000") as [string, string];
    return { check, detail, lanes };
  }).sort((a, b) => order.get(a.check)! - order.get(b.check)! || a.detail.localeCompare(b.detail));
}

/** README sections the canonical README lacks (spec: "not documented yet" is itself a pending item). */
export function missingSections(pkg: PackageEntry): string[] {
  return (["install", "usage", "limitations"] as const).filter(name => pkg[name] === undefined);
}

/** Number of pending items on a page: unmet check groups, missing sections, backlog rows, missing lanes. */
export function pendingCount(pkg: PackageEntry, details: readonly string[]): number {
  return unmetChecks(pkg, details).length + missingSections(pkg).length + (pkg.what === "" ? 1 : 0) + pkg.backlogTotal + pkg.missingLanes.length;
}

/** The package's own rung: the host report's tier, or null when no lane carries one. */
export function packageRung(pkg: PackageEntry): { readonly lane: Lane; readonly rung: Rung } | null {
  for (const lane of pkg.lanes) if (lane.rung !== undefined && lane.rung.lane !== true) return { lane, rung: lane.rung };
  return null;
}
