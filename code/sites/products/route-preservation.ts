/**
 * route-preservation.ts — PF-011: the products deploy must leave every
 * pre-existing route alone.
 *
 * Two independent checks, both fail-closed:
 *
 *   dry-run   `forme deploy --dry-run` prints a JSON plan.  Every file it
 *             would write must sit under one of the routes this deploy owns
 *             (OWNED_PREFIXES: `products/`, `factory/`, `about/`), and nothing
 *             may be deleted or fail.  Anything else would touch a sibling site.
 *   urls      prints the live URL of every preserved route, one per line, for
 *             the post-deploy `curl -sfI` loop in deploy-products.yml.
 *
 * Usage (from this directory):
 *   tsx route-preservation.ts dry-run <plan.json>
 *   tsx route-preservation.ts urls
 *
 * The route list lives in `preserved-routes.txt` so the workflow and the unit
 * tests read the same data.
 */

import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const LIVE_ORIGIN = "https://adhithyan15.github.io/coding-adventures";

/**
 * The top-level directories of gh-pages that the products deploy owns.  The
 * deploy may create, update and (never) delete files under these and nowhere
 * else.  `factory/` and `about/` joined `products/` with the prose pages.
 */
export const OWNED_PREFIXES: readonly string[] = ["products/", "factory/", "about/"];

/** Parse the route list; throws on anything that is not a plain site route. */
export function parseRouteList(text: string): string[] {
  const routes: string[] = [];
  for (const [index, raw] of text.split(/\r?\n/).entries()) {
    const line = raw.trim();
    if (line === "" || line.startsWith("#")) continue;
    const at = `preserved-routes.txt:${index + 1}`;
    if (!/^\/[A-Za-z0-9._\-\/]*$/.test(line)) throw new Error(`${at}: not a site-relative route: ${line}`);
    if (line.split("/").includes("..")) throw new Error(`${at}: route escapes the site: ${line}`);
    if (OWNED_PREFIXES.some(prefix => `${line}`.startsWith(`/${prefix}`))) {
      throw new Error(`${at}: ${line} belongs to the products deploy, not the preserved set`);
    }
    if (routes.includes(line)) throw new Error(`${at}: duplicate route ${line}`);
    routes.push(line);
  }
  if (routes.length === 0) throw new Error("preserved-routes.txt lists no routes");
  return routes;
}

export function liveUrls(routes: readonly string[]): string[] {
  return routes.map(route => `${LIVE_ORIGIN}${route}`);
}

/** Pull the JSON plan out of command output that may carry npm banner lines. */
export function extractPlan(output: string): unknown {
  const start = output.indexOf("{");
  if (start < 0) throw new Error("deploy dry-run printed no JSON plan");
  try {
    return JSON.parse(output.slice(start));
  } catch {
    throw new Error("deploy dry-run plan is not valid JSON");
  }
}

/** Return every reason the plan is unsafe; an empty array means it touches only the owned routes. */
export function assertPlanTouchesOnlyOwnedRoutes(plan: unknown): string[] {
  const problems: string[] = [];
  const root = plan as {
    status?: unknown;
    files?: Record<string, { action?: unknown }>;
    summary?: { deleted?: unknown; failed?: unknown };
  } | null;
  if (root === null || typeof root !== "object" || root.files === undefined || typeof root.files !== "object") {
    return ["plan has no files table"];
  }
  if (root.status !== "success") problems.push(`plan status is ${String(root.status)}, expected success`);
  const entries = Object.entries(root.files);
  if (entries.length === 0) problems.push("plan lists no files");
  for (const [path, entry] of entries) {
    if (!OWNED_PREFIXES.some(prefix => path.startsWith(prefix)) || path.split("/").includes("..")) {
      problems.push(`plan touches ${path} (${String(entry?.action)}) outside the owned routes (${OWNED_PREFIXES.join(", ")})`);
    } else if (entry?.action === "delete") {
      problems.push(`plan deletes ${path}`);
    }
  }
  if (root.summary?.deleted !== 0) problems.push(`plan summary deleted=${String(root.summary?.deleted)}, expected 0`);
  if (root.summary?.failed !== 0) problems.push(`plan summary failed=${String(root.summary?.failed)}, expected 0`);
  return problems;
}

const here = dirname(fileURLToPath(import.meta.url));

export function loadPreservedRoutes(): string[] {
  return parseRouteList(readFileSync(resolve(here, "preserved-routes.txt"), "utf8"));
}

if (process.argv[1] !== undefined && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [command, file] = process.argv.slice(2);
  if (command === "urls") {
    process.stdout.write(`${liveUrls(loadPreservedRoutes()).join("\n")}\n`);
  } else if (command === "dry-run" && file !== undefined) {
    const problems = assertPlanTouchesOnlyOwnedRoutes(extractPlan(readFileSync(file, "utf8")));
    if (problems.length > 0) {
      process.stderr.write(`route preservation failed:\n${problems.join("\n")}\n`);
      process.exitCode = 1;
    } else {
      process.stdout.write("route preservation: dry-run touches only products/, factory/ and about/\n");
    }
  } else {
    process.stderr.write("usage: route-preservation.ts dry-run <plan.json> | urls\n");
    process.exitCode = 2;
  }
}
