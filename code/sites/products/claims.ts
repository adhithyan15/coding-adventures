/**
 * claims.ts — the fail-closed "claims lint" for product pages.
 *
 * PF00 §5.4 gate 3 says a product page may only claim what the repository can
 * back up.  model.ts already enforces the vocabulary and the "limitations are
 * required below Live" rule; this module adds the checks that need the real
 * repository and the privacy deny-list (gate 5):
 *
 *   1. every evidence path and source path exists at HEAD;
 *   2. `Live` is only claimed when the demo link points at a route that is in
 *      the preserved/deployed list (a page or app anyone can open now);
 *   3. `Kernel-checked` is refused until a lint can verify the `.pif` claim
 *      chain on main, so nobody can assert it by typing the word;
 *   4. no text contains an absolute home path, an email address, or a word on
 *      the private wordlist.
 *
 * The wordlist is supplied out-of-band (env var naming an untracked file) so
 * the deny-list itself discloses nothing.  If the variable is set but the file
 * cannot be read, the lint throws: it fails closed, never open.
 *
 * Numbers-must-match-`portfolio-stats.json` (also gate 3) is not checked here
 * because the stats file does not exist yet; it arrives with the generated
 * inputs backlog item.
 */

import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { relative, resolve } from "node:path";
import type { ProductModel } from "./model.ts";
import { waybackEntries, waybackStrings, type WaybackCollection } from "./wayback-model.ts";

/** Public URL prefix of the GitHub Pages project site. */
export const SITE_PREFIX = "/coding-adventures";

/**
 * Routes already deployed on the site (PF00 §5.1 and Appendix B).  The
 * route-preservation gate (PF-011) owns the authoritative list; this copy is
 * what a `Live` claim is checked against.
 */
export const DEPLOYED_ROUTES: readonly string[] = [
  "/",
  "/transistors/",
  "/logic-gates/",
  "/arithmetic/",
  "/arm1-web/",
  "/busicom/",
  "/eniac/",
  "/electronics-visualizers/",
  "/nib-web/",
  "/lattice/",
  "/commonmark/",
  "/code39/",
  "/engram/",
  "/engram-docs/",
  "/task-app/",
  "/mosaic/",
  "/journal/",
  "/ml-learning/",
  "/language-ladder/",
  "/human-languages/books/",
  "/mosaic-docs/",
  // Deployed by their own workflows (deploy-visicalc.yml, deploy-macsyma.yml,
  // deploy-unix-history.yml, each publishing to gh-pages under this directory).
  "/visicalc/",
  "/macsyma/",
  "/unix-history/",
  "/blog/index.html",
  "/blog/rss.xml",
];

const EMAIL = /[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+/;
const HOME_PATH = /(?:\/Users\/|\/home\/|[A-Za-z]:\\Users\\|~\/)/;

export interface ClaimsOptions {
  /** Repository root used to resolve every path. */
  readonly repoRoot: string;
  /** Private deny-list words (already lower-cased). */
  readonly wordlist?: readonly string[];
  /**
   * Existence probe, injectable for tests.  The default asks git whether the
   * path exists at HEAD, so the answer is the same in a sparse checkout and a
   * full one (a filesystem probe gives false failures in a sparse worktree).
   */
  readonly exists?: (absolute: string) => boolean;
}

/** Return every violation found; an empty array means the page may publish. */
export function lintProduct(model: ProductModel, options: ClaimsOptions): string[] {
  const exists = options.exists ?? (absolute => existsAtHead(options.repoRoot, absolute));
  const problems: string[] = [];
  const at = `${model.slug}`;

  for (const path of new Set([...model.paths, ...model.evidence.map(e => e.path), ...model.screenshots.map(s => s.src)])) {
    if (!exists(resolve(options.repoRoot, path))) {
      problems.push(`${at}: path does not exist at HEAD: ${path}`);
    }
  }

  if (model.status === "Live") {
    const route = stripPrefix(model.demo.href);
    const backed = (model.demo.kind === "app" || model.demo.kind === "page") &&
      route !== null && DEPLOYED_ROUTES.includes(route);
    if (!backed) {
      problems.push(`${at}: status Live needs an app/page demo on a deployed route, got ${model.demo.href}`);
    }
  }

  if (model.evidence.some(e => e.badge === "Kernel-checked")) {
    problems.push(`${at}: Kernel-checked cannot be asserted until the .pif claim-chain lint exists`);
  }

  problems.push(...lintText(collectStrings(model), at, options.wordlist ?? []));
  return problems;
}

/**
 * The claims lint for the wayback collection: the same fail-closed rules as a
 * product page, applied to every card.
 *
 *   1. every source path, spec path and year source exists at HEAD (the
 *      path-existence rule of the portfolio claims lint);
 *   2. `Live` is only claimed when the demo link is on a deployed route;
 *   3. a demo on a route that is not deployed yet is allowed below Live (the
 *      card says so in its note), but it must still be a site route;
 *   4. product links name a product page that exists (`knownProducts`);
 *   5. no absolute home path, email address or private-wordlist word.
 */
export function lintWayback(collection: WaybackCollection, knownProducts: ReadonlySet<string>, options: ClaimsOptions): string[] {
  const exists = options.exists ?? (absolute => existsAtHead(options.repoRoot, absolute));
  const problems: string[] = [];
  for (const entry of waybackEntries(collection)) {
    const at = `wayback:${entry.id}`;
    const paths = new Set([...entry.sources, ...(entry.spec === null ? [] : [entry.spec]), ...(entry.yearSource === null ? [] : [entry.yearSource])]);
    for (const path of paths) {
      if (!exists(resolve(options.repoRoot, path))) problems.push(`${at}: path does not exist at HEAD: ${path}`);
    }
    if (entry.status === "Live") {
      const route = entry.demo === null ? null : entry.demo.href;
      if (route === null || !DEPLOYED_ROUTES.includes(route)) {
        problems.push(`${at}: status Live needs a demo on a deployed route, got ${route ?? "none"}`);
      }
    }
    if (entry.product !== null && !knownProducts.has(entry.product)) {
      problems.push(`${at}: product ${entry.product} has no product page`);
    }
  }
  problems.push(...lintText(waybackStrings(collection), "wayback.collection", options.wordlist ?? []));
  return problems;
}

/**
 * The privacy deny-list (PF00 5.4 gate 5) over any set of strings: no absolute
 * home path, no email address, nothing on the private wordlist.  Shared by the
 * product records and the prose pages.  Findings never repeat a wordlist term.
 */
export function lintText(texts: readonly string[], at: string, wordlist: readonly string[] = []): string[] {
  const problems: string[] = [];
  for (const text of texts) {
    if (HOME_PATH.test(text)) problems.push(`${at}: absolute home path in text: ${text.slice(0, 60)}`);
    if (EMAIL.test(text)) problems.push(`${at}: email address in text: ${text.slice(0, 60)}`);
    const lowered = text.toLowerCase();
    for (const word of wordlist) {
      if (lowered.includes(word)) problems.push(`${at}: text matches the private wordlist`);
    }
  }
  return problems;
}

/**
 * Does `absolute` (inside `repoRoot`) exist at git HEAD, as a file or a
 * directory?  Uses `git ls-tree` (one listing per run), which never touches the working tree.
 *
 * TODO(PF-002): this module duplicates `code/scripts/portfolio_claims_lint.py`
 * (PR #20596).  Once that script is on main, verify.ts and the vitest should
 * invoke it and this file should be deleted, leaving one source of truth.
 */
export function existsAtHead(repoRoot: string, absolute: string): boolean {
  const rel = relative(repoRoot, absolute).split("\\").join("/");
  if (rel === "" || rel.startsWith("..")) return false;
  return headTree(repoRoot).has(rel);
}

/**
 * The git executable to run.  `git` on PATH is the normal answer.  Windows CI
 * runs package builds with a PATH that can lack Git even though Git for Windows
 * is installed (the products tests failed there with `spawnSync git ENOENT`),
 * so on Windows we also try Git's standard install locations.  If none exists
 * we return plain "git" and let the spawn fail: the lint never falls back to
 * the filesystem, because untracked files must not count as evidence.
 */
export function gitExecutable(
  platform: NodeJS.Platform = process.platform,
  env: NodeJS.ProcessEnv = process.env,
  exists: (path: string) => boolean = existsSync,
): string {
  if (platform !== "win32") return "git";
  const onPath = (env.PATH ?? env.Path ?? "")
    .split(";")
    .filter(dir => dir !== "")
    .map(dir => `${dir.replace(/[\\/]+$/, "")}\\git.exe`);
  const roots = [env.ProgramFiles, env["ProgramFiles(x86)"], env.ProgramW6432, "C:\\Program Files"]
    .filter((root): root is string => typeof root === "string" && root !== "");
  const installed = roots.flatMap(root => [`${root}\\Git\\cmd\\git.exe`, `${root}\\Git\\bin\\git.exe`]);
  return [...onPath, ...installed].find(candidate => exists(candidate)) ?? "git";
}

const headTrees = new Map<string, Set<string>>();

/** Every file and directory path in HEAD's tree, listed once per repo root. */
function headTree(repoRoot: string): Set<string> {
  let tree = headTrees.get(repoRoot);
  if (tree === undefined) {
    const listing = execFileSync(gitExecutable(), ["ls-tree", "-r", "-t", "--name-only", "-z", "HEAD"], {
      cwd: repoRoot,
      encoding: "utf8",
      maxBuffer: 1 << 30,
    });
    tree = new Set(listing.split("\0").filter(name => name !== ""));
    headTrees.set(repoRoot, tree);
  }
  return tree;
}

/**
 * Load the private wordlist named by `PORTFOLIO_PRIVACY_WORDLIST`, if any.
 * Unset means "no private list for this run"; set-but-unreadable throws.
 */
export function loadWordlist(env: NodeJS.ProcessEnv = process.env): string[] {
  const file = env.PORTFOLIO_PRIVACY_WORDLIST;
  if (file === undefined || file === "") return [];
  const words = readFileSync(file, "utf8")
    .split(/\r?\n/)
    .map(line => line.trim().toLowerCase())
    .filter(line => line.length > 0 && !line.startsWith("#"));
  return words;
}

function stripPrefix(href: string): string | null {
  if (!href.startsWith(`${SITE_PREFIX}/`)) return null;
  return href.slice(SITE_PREFIX.length).split(/[?#]/)[0] ?? null;
}

function collectStrings(value: unknown): string[] {
  if (typeof value === "string") return [value];
  if (Array.isArray(value)) return value.flatMap(collectStrings);
  if (typeof value === "object" && value !== null) return Object.values(value).flatMap(collectStrings);
  return [];
}
