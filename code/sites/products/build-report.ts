/**
 * build-report.ts — the sanitised, publishable Forme build report.
 *
 * Forme's own report (`dist/.forme-build-report.json`) is machine-local:
 * cache hit counts, per-stage revisions and a build id that is only known
 * once the pipeline has finished.  It cannot ride along in the deploy input,
 * which `forme build` writes before any post-build script runs.  So the
 * render stage publishes this smaller report as ordinary routes:
 *
 *   /products/build-report.json          machine-readable
 *   /products/build-report/index.html    the same facts for people
 *
 * What it carries: the pipeline name, the ordered stage list, and for every
 * other output file its byte length and sha256.  What it deliberately omits:
 * absolute paths, host or user data, cache statistics, and wall-clock
 * timings.  Timings would make two clean builds differ, and
 * `product-build.test.ts` requires byte-identical output, so they are
 * dropped (Forme's report carries none either).
 *
 * `contentId` stands in for a build id: the sha256 of the sorted
 * `path:sha256` lines.  It changes exactly when any published page changes.
 * `verify.ts` recomputes every hash from the bytes on disk and checks the
 * stage list against the real report, so this file cannot drift or lie.
 */

import { createHash } from "node:crypto";

/** The stage list of `forme.config.ts`, in order.  verify.ts cross-checks it. */
export const PIPELINE_STAGES: readonly { readonly id: string; readonly stage: string }[] = [
  { id: "source", stage: "@coding-adventures/forme-source-fs" },
  { id: "parse", stage: "@coding-adventures/site-products-parse" },
  { id: "resolve-assets", stage: "@coding-adventures/forme-resolve-asset-refs-fs" },
  { id: "route", stage: "@coding-adventures/forme-router" },
  { id: "render", stage: "@coding-adventures/site-products-render" },
  { id: "load-assets", stage: "@coding-adventures/forme-load-assets-fs" },
  { id: "emit", stage: "@coding-adventures/forme-emit-site-fs" },
];

export const REPORT_JSON_ROUTE = "/products/build-report.json";
export const REPORT_PAGE_ROUTE = "/products/build-report/index.html";
/** The slug a product may not use: it would collide with the report page. */
export const REPORT_SLUG = "build-report";

export interface ReportOutput {
  readonly path: string;
  readonly bytes: number;
  readonly sha256: string;
}

export interface PublishedBuildReport {
  readonly schemaVersion: 1;
  readonly pipeline: string;
  readonly reproducible: true;
  readonly contentId: string;
  readonly stages: readonly { readonly id: string; readonly stage: string }[];
  readonly outputs: readonly ReportOutput[];
  readonly notes: readonly string[];
}

/** Hash a rendered page the way verify.ts will hash it on disk. */
export function describeOutput(route: string, html: string): ReportOutput {
  const bytes = Buffer.from(html, "utf8");
  return {
    path: route.replace(/^\//, ""),
    bytes: bytes.byteLength,
    sha256: createHash("sha256").update(bytes).digest("hex"),
  };
}

export function buildReport(outputs: readonly ReportOutput[]): PublishedBuildReport {
  const sorted = [...outputs].sort((a, b) => a.path.localeCompare(b.path));
  const contentId = createHash("sha256")
    .update(sorted.map(output => `${output.path}:${output.sha256}\n`).join(""))
    .digest("hex");
  return {
    schemaVersion: 1,
    pipeline: "coding-adventures-products",
    reproducible: true,
    contentId: `sha256:${contentId}`,
    stages: PIPELINE_STAGES,
    outputs: sorted,
    notes: [
      "Hashes cover every page except this report and its human-readable page.",
      "No timings, absolute paths or machine data are recorded, so two clean builds publish identical reports.",
    ],
  };
}

export function reportJson(report: PublishedBuildReport): string {
  return `${JSON.stringify(report, null, 2)}\n`;
}
