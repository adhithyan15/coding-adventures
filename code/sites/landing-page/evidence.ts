/**
 * The generated evidence strip.
 *
 * Every number on the landing page comes from one file,
 * `code/sites/data/portfolio-stats.json`, which `code/scripts/portfolio_stats.py`
 * writes from `git ls-tree` at a recorded commit. Nothing here counts anything;
 * this module only reads that file, checks its shape, and formats it. That is
 * what lets `verify.ts` and the unit tests prove "the page says what the JSON
 * says" without a second copy of the figures.
 *
 * A worked example. Given
 *
 *     { "commit": "43904daec380...", "commitDate": "2026-12-01",
 *       "commitsOnMain": 18561, "counts": { "packages": 6019, ... } }
 *
 * the strip shows "18,561 Commits on main", "6,019 Packages", and the stamp
 * "As of 43904daec38, 2026-12-01".
 *
 * Prose can use the same numbers through `{token}` placeholders (see
 * `fillTokens`), so even a sentence such as "in 18 languages" is generated.
 */

import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import type { LandingStat } from "./model.ts";

/** The subset of portfolio-stats.json the landing page reads. */
export interface PortfolioStats {
  readonly commit: string;
  readonly commitDate: string;
  readonly commitsOnMain: number;
  readonly hostLanguageLanes: number;
  readonly packages: number;
  readonly specs: number;
  readonly lessons: number;
  readonly capabilityManifests: number;
}

/** What the renderer needs: the strip items, the stamp, and prose tokens. */
export interface Evidence {
  readonly items: readonly LandingStat[];
  /** Eleven-character commit prefix, the length the portfolio docs use. */
  readonly sha: string;
  readonly date: string;
  readonly tokens: Readonly<Record<string, string>>;
}

/** Thousands separators are fixed to en-US so the output never depends on the build machine's locale. */
export function formatCount(value: number): string {
  return new Intl.NumberFormat("en-US").format(value);
}

/** Validate the stats file and pick out the fields the page shows. */
export function parseStats(value: unknown): PortfolioStats {
  const root = record(value, "portfolio stats");
  const counts = record(root.counts, "counts");
  const lanes = record(root.hostLanguageLanes, "hostLanguageLanes");
  const commit = root.commit;
  if (typeof commit !== "string" || !/^[0-9a-f]{40}$/.test(commit)) {
    throw new Error("portfolio stats: commit must be a 40-character lowercase hex SHA");
  }
  const commitDate = root.commitDate;
  if (typeof commitDate !== "string" || !/^\d{4}-\d{2}-\d{2}$/.test(commitDate)) {
    throw new Error("portfolio stats: commitDate must be YYYY-MM-DD");
  }
  return {
    commit,
    commitDate,
    commitsOnMain: count(root, "commitsOnMain"),
    hostLanguageLanes: count(lanes, "count"),
    packages: count(counts, "packages"),
    specs: count(counts, "specs"),
    lessons: count(counts, "lessonShards"),
    capabilityManifests: count(counts, "requiredCapabilitiesFiles"),
  };
}

/** Turn validated stats into the strip. The order here is the order on the page. */
export function buildEvidence(stats: PortfolioStats): Evidence {
  const items: readonly LandingStat[] = [
    { value: formatCount(stats.commitsOnMain), label: "Commits on main" },
    { value: formatCount(stats.hostLanguageLanes), label: "Host-language lanes" },
    { value: formatCount(stats.packages), label: "Packages" },
    { value: formatCount(stats.specs), label: "Specs" },
    { value: formatCount(stats.lessons), label: "Lessons" },
    { value: formatCount(stats.capabilityManifests), label: "Capability manifests" },
  ];
  return {
    items,
    sha: stats.commit.slice(0, 11),
    date: stats.commitDate,
    tokens: {
      lanes: formatCount(stats.hostLanguageLanes),
      packages: formatCount(stats.packages),
    },
  };
}

/** Read and format the stats file at `path` (relative to the working directory). */
export async function loadEvidence(path: string): Promise<Evidence> {
  const raw = await readFile(resolve(path), "utf8");
  return buildEvidence(parseStats(JSON.parse(raw)));
}

/**
 * Replace `{name}` placeholders with generated values. An unknown placeholder
 * is an error rather than literal braces on the page.
 */
export function fillTokens(template: string, tokens: Readonly<Record<string, string>>): string {
  return template.replace(/\{([a-z]+)\}/g, (_match, name: string) => {
    const replacement = tokens[name];
    if (replacement === undefined) throw new Error(`landing: unknown token {${name}}`);
    return replacement;
  });
}

function record(value: unknown, name: string): Readonly<Record<string, unknown>> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`portfolio stats: ${name} must be an object`);
  }
  return value as Readonly<Record<string, unknown>>;
}

function count(value: Readonly<Record<string, unknown>>, key: string): number {
  const result = value[key];
  if (typeof result !== "number" || !Number.isInteger(result) || result < 0) {
    throw new Error(`portfolio stats: ${key} must be a non-negative integer`);
  }
  return result;
}
