/**
 * stats.ts — the generated numbers the prose pages may print.
 *
 * `code/sites/data/portfolio-stats.json` (counts, monthly growth, the Rust
 * dependency ladder) and `ci-time-series.json` (pull-request CI wall-clock
 * percentiles) are produced by `code/scripts/portfolio_stats.py`.  This module
 * loads them and checks just the fields the pages read, so a schema change
 * stops the build instead of drawing an empty chart.
 */

import { readFileSync } from "node:fs";
import { resolve } from "node:path";

export interface GrowthRow {
  readonly month: string;
  readonly buildFiles: number;
  readonly packages: number;
  readonly specs: number;
  readonly lessonShards: number | null;
}

export interface PortfolioStats {
  readonly commit: string;
  readonly commitDate: string;
  readonly commitsOnMain: number;
  readonly counts: Readonly<Record<string, number>>;
  readonly growth: readonly GrowthRow[];
  readonly rustDependencyLadder: {
    readonly crates: number;
    readonly withoutRegistryDepsAnyKind: number;
    readonly withRegistryRuntimeDeps: number;
  };
}

export interface CiRow {
  readonly date: string;
  readonly n: number;
  readonly p50Minutes: number;
  readonly p90Minutes: number;
}

export interface CiSeries {
  readonly series: readonly CiRow[];
}

export function loadStats(dir: string): { stats: PortfolioStats; ci: CiSeries } {
  const stats = JSON.parse(readFileSync(resolve(dir, "portfolio-stats.json"), "utf8")) as PortfolioStats;
  const ci = JSON.parse(readFileSync(resolve(dir, "ci-time-series.json"), "utf8")) as CiSeries;
  checkStats(stats, ci);
  return { stats, ci };
}

export function checkStats(stats: PortfolioStats, ci: CiSeries): void {
  const num = (v: unknown, at: string) => {
    if (typeof v !== "number" || !Number.isFinite(v)) throw new Error(`portfolio stats: ${at} must be a number`);
  };
  if (typeof stats.commit !== "string" || !/^[0-9a-f]{40}$/.test(stats.commit)) throw new Error("portfolio stats: commit must be a 40-hex sha");
  num(stats.commitsOnMain, "commitsOnMain");
  if (!Array.isArray(stats.growth) || stats.growth.length < 2) throw new Error("portfolio stats: growth needs at least two months");
  for (const [i, row] of stats.growth.entries()) {
    for (const key of ["buildFiles", "packages", "specs"] as const) num(row[key], `growth[${i}].${key}`);
  }
  for (const key of ["crates", "withoutRegistryDepsAnyKind", "withRegistryRuntimeDeps"] as const) {
    num(stats.rustDependencyLadder?.[key], `rustDependencyLadder.${key}`);
  }
  if (!Array.isArray(ci.series) || ci.series.length < 2) throw new Error("ci time series: needs at least two rows");
  for (const [i, row] of ci.series.entries()) {
    if (!/^\d{4}-\d{2}-\d{2}$/.test(row.date)) throw new Error(`ci time series: series[${i}].date must be YYYY-MM-DD`);
    for (const key of ["n", "p50Minutes", "p90Minutes"] as const) num(row[key], `ci series[${i}].${key}`);
  }
}
