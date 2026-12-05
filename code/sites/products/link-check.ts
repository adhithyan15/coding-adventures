/**
 * link-check.ts — a link checker over the whole built products site (PF-021).
 *
 * "No broken internal links" is a stress-test goal for the docs sites, and it
 * is only worth something if it covers every page, so this checks them all.
 * It walks the emitted files and, for every `<a href>` in every HTML page:
 *
 *   - a link into one of this deploy's directories (`products/`, `factory/`,
 *     `about/`) must resolve to an emitted file, and a `#fragment` must be an
 *     `id` in that file;
 *   - a link to the rest of the GitHub Pages site (the landing page, the
 *     blog, the visualizers) is a route this deploy does not own, so it must
 *     be one `preserved-routes.txt` names (a deeper path under a preserved
 *     route, such as a blog post, is accepted: the other deploy owns it);
 *   - an `https://` link to another host is counted, not fetched: the build
 *     must work offline and be reproducible;
 *   - `#fragment` alone must be an `id` of the same page.
 *
 * It is a pure function of the directory, so `verify.ts` runs it after every
 * build and a test runs it on a fixture site with deliberate breakage.
 */

import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, posix, resolve } from "node:path";
import { DEPLOYED_ROUTES } from "./claims.ts";
import { parseRouteList } from "./route-preservation.ts";
import { parseWaybackCollection, waybackEntries } from "./wayback-model.ts";

export interface LinkReport {
  readonly pages: number;
  readonly internal: number;
  readonly otherSite: number;
  readonly external: number;
  readonly problems: readonly string[];
}

export interface LinkCheckOptions {
  /** URL prefix of the site, e.g. `/coding-adventures`. */
  readonly base: string;
  /** Top-level directories of the checked build that this deploy owns. */
  readonly ownedDirs: readonly string[];
  /** Routes other deploys own, e.g. `/blog/`, `/eniac/` (from preserved-routes.txt). */
  readonly preservedRoutes: readonly string[];
}

function walk(root: string, prefix = ""): string[] {
  const out: string[] = [];
  for (const name of readdirSync(join(root, prefix)).sort()) {
    const rel = prefix === "" ? name : `${prefix}/${name}`;
    if (statSync(join(root, rel)).isDirectory()) out.push(...walk(root, rel));
    else out.push(rel);
  }
  return out;
}

/** The ids declared in a page, including `name` anchors. */
function idsOf(page: string): Set<string> {
  return new Set([...page.matchAll(/\sid="([^"]*)"/g)].map(m => decodeEntities(m[1]!)));
}

function decodeEntities(value: string): string {
  return value.replaceAll("&quot;", '"').replaceAll("&#39;", "'").replaceAll("&lt;", "<").replaceAll("&gt;", ">").replaceAll("&amp;", "&");
}

/** The directory a preserved route stands for: `/blog/index.html` and `/eniac/` own everything below them. */
function ownedTree(preserved: string): string {
  return preserved.endsWith("index.html") ? preserved.slice(0, -"index.html".length) : preserved.endsWith("/") ? preserved : preserved;
}

export function checkLinks(root: string, options: LinkCheckOptions): LinkReport {
  const files = walk(root);
  const pages = new Map<string, string>();
  for (const file of files) if (file.endsWith(".html")) pages.set(file, readFileSync(join(root, file), "utf8"));
  const emitted = new Set(files);
  const ids = new Map<string, Set<string>>();
  for (const [file, text] of pages) ids.set(file, idsOf(text));

  const problems: string[] = [];
  let internal = 0;
  let otherSite = 0;
  let external = 0;

  for (const [file, text] of pages) {
    for (const match of text.matchAll(/<a\s[^>]*?href="([^"]*)"/g)) {
      const href = decodeEntities(match[1]!);
      const at = `${file}: ${href}`;
      if (/^https?:\/\//i.test(href)) { external += 1; continue; }
      if (/^mailto:/i.test(href)) continue;
      const hash = href.indexOf("#");
      const path = hash < 0 ? href : href.slice(0, hash);
      const fragment = hash < 0 ? "" : decodeURIComponent(href.slice(hash + 1));

      if (path === "") {
        internal += 1;
        if (fragment !== "" && !ids.get(file)!.has(fragment)) problems.push(`${at} (no such id on this page)`);
        continue;
      }
      if (!path.startsWith("/")) { problems.push(`${at} (relative links are not used on this site)`); continue; }
      if (!path.startsWith(`${options.base}/`)) { problems.push(`${at} (outside ${options.base})`); continue; }

      const route = path.slice(options.base.length);                        // "/products/kiln/"
      const first = route.split("/")[1] ?? "";
      if (!options.ownedDirs.includes(first)) {
        otherSite += 1;
        const known = route === "/" || options.preservedRoutes.some(preserved => route === preserved || (ownedTree(preserved) !== "/" && route.startsWith(ownedTree(preserved))));
        if (!known) problems.push(`${at} (a route this deploy neither owns nor preserves)`);
        continue;
      }
      internal += 1;
      const target = posix.normalize(route.slice(1));
      const candidate = target.endsWith("/") ? `${target}index.html` : target;
      if (!emitted.has(candidate)) { problems.push(`${at} (no emitted file ${candidate})`); continue; }
      if (fragment !== "") {
        const set = ids.get(candidate);
        if (set === undefined) problems.push(`${at} (fragment on a non-HTML file)`);
        else if (!set.has(fragment)) problems.push(`${at} (no id ${JSON.stringify(fragment)} in ${candidate})`);
      }
    }
  }
  return { pages: pages.size, internal, otherSite, external, problems };
}

/**
 * The options for this site: the owned directories, the routes other deploys
 * keep (`preserved-routes.txt`, and `DEPLOYED_ROUTES` for the sites that
 * deploy beside this one), and the wayback demo routes that are not deployed
 * yet.  Those last are deliberate forward links: the claims lint only allows a
 * card to point at an undeployed route below `Live` and the card's note says
 * so ("the live page deploys with an open pull request"), so a card without a
 * note is reported by `pendingRoutes` throwing.
 */
export function productsLinkOptions(siteDir: string): LinkCheckOptions {
  const preserved = parseRouteList(readFileSync(resolve(siteDir, "preserved-routes.txt"), "utf8"));
  const wayback = parseWaybackCollection(JSON.parse(readFileSync(resolve(siteDir, "data/wayback.collection"), "utf8")));
  const pending: string[] = [];
  for (const entry of waybackEntries(wayback)) {
    if (entry.demo === null || DEPLOYED_ROUTES.includes(entry.demo.href)) continue;
    if (entry.note === null) throw new Error(`wayback entry ${entry.id} links the undeployed route ${entry.demo.href} without a note saying so`);
    pending.push(entry.demo.href);
  }
  return { base: "/coding-adventures", ownedDirs: ["products", "factory", "about"], preservedRoutes: [...preserved, ...DEPLOYED_ROUTES, ...pending] };
}
