/**
 * Web-quality targets for the Forme-generated products site (PF00 §5.4 gate 1).
 *
 * This reuses the FM-B070 harness in `release-web-quality.ts` unchanged: the
 * same median-of-five Lighthouse audit (`LIGHTHOUSE_SAMPLE_COUNT`), the same
 * strict Content-Security-Policy on the loopback server, the same no-script
 * fallback inspection.  Only the mount and the targets differ.  The products
 * site must already be built (`cd ../products && npm run build:clean`).
 * Targets cover the catalog, a product page, the wayback collection
 * (/products/wayback/, ~50 KB: 31 entry cards and a compact index of the 44 gate-level CPUs, whose cards are on /products/wayback/gate-level/) and the four prose pages
 * (/factory/, /factory/lessons/, /factory/playbook/, /about/).
 *
 * Budgets, set from the built pages (catalog ~20 KB, product page ~14-18 KB):
 *   - accessibility exactly 1.00 on every sample, performance median >= 0.95;
 *   - total transfer ceilings with headroom for growth, zero script bytes;
 *   - the initial DOM (no JavaScript at all) already holds the content.
 */
import type { QualityTarget, StaticMount } from "./web-quality.js";

/** Public URL prefix of the products pages on GitHub Pages. */
export const PRODUCTS_ROUTE_PREFIX = "/coding-adventures/products/";
/**
 * The top-level directories the products deploy owns (it publishes the catalog
 * and product pages under `products/`, the "How it's built" pages under
 * `factory/` and the maintainer page under `about/`).
 */
export const PRODUCTS_OWNED_DIRS = ["products", "factory", "about"] as const;
/** Directory, relative to this package, that holds the built site: one folder per owned directory. */
export const PRODUCTS_DIST_DIR = "../products/dist";
/** Where the retained summary goes (inside this package's `dist/`). */
export const PRODUCTS_SUMMARY_FILE = "dist/.forme-products-web-quality.json";

export const productsTargets: readonly QualityTarget[] = [
  {
    id: "products-catalog",
    route: PRODUCTS_ROUTE_PREFIX,
    document: `${PRODUCTS_DIST_DIR}/products/index.html`,
    performanceMinimum: 0.95,
    accessibilityMinimum: 1,
    resources: { total: 96 * 1024, script: 0 },
    fallback: {
      requiredSelectors: ["header.site-header nav[aria-label]", "main#main", "main#main section.line ul.cards"],
      minimumTextCharacters: 2_000,
      minimumLinks: 20,
      minimumListItems: 20,
      maximumScripts: 0,
    },
  },
  {
    id: "products-kiln",
    route: `${PRODUCTS_ROUTE_PREFIX}kiln/`,
    document: `${PRODUCTS_DIST_DIR}/products/kiln/index.html`,
    performanceMinimum: 0.95,
    accessibilityMinimum: 1,
    resources: { total: 64 * 1024, script: 0 },
    fallback: {
      requiredSelectors: ["header.site-header nav[aria-label]", "main#main", "footer.site-footer a[href]"],
      minimumTextCharacters: 1_500,
      minimumLinks: 10,
      minimumListItems: 10,
      maximumScripts: 0,
    },
  },
  {
    id: "products-forme",
    route: `${PRODUCTS_ROUTE_PREFIX}forme/`,
    document: `${PRODUCTS_DIST_DIR}/products/forme/index.html`,
    performanceMinimum: 0.95,
    accessibilityMinimum: 1,
    resources: { total: 64 * 1024, script: 0 },
    fallback: {
      requiredSelectors: ["main#main header.showcase h1", "aside.showcase-flow ol", "section#benefits .benefit-card", "section#evidence", "section#not-done"],
      minimumTextCharacters: 2_000,
      minimumLinks: 10,
      minimumListItems: 10,
      maximumScripts: 0,
    },
  },
  {
    // The wayback collection: 75 entry cards in five sections.  The ceiling
    // leaves about 100% headroom over the built size (~95 KB) because every new
    // simulator adds a card; the cards use content-visibility so the long list
    // stays cheap to render.
    id: "products-wayback",
    route: `${PRODUCTS_ROUTE_PREFIX}wayback/`,
    document: `${PRODUCTS_DIST_DIR}/products/wayback/index.html`,
    performanceMinimum: 0.95,
    accessibilityMinimum: 1,
    resources: { total: 192 * 1024, script: 0 },
    fallback: {
      requiredSelectors: ["header.site-header nav[aria-label]", "main#main", "footer.site-footer a[href]", "main#main section#gate-level-cpu-zoo p.names", "main#main section#early-computers li.card a.button", "main#main details.sources"],
      minimumTextCharacters: 6_000,
      minimumLinks: 100,
      minimumListItems: 30,
      maximumScripts: 0,
    },
  },
  {
    // The gate-level zoo's 44 cards, split out of the wayback page: carrying
    // them inline made the page 96 KB and its performance score exactly 0.95.
    id: "products-wayback-gate-level",
    route: `${PRODUCTS_ROUTE_PREFIX}wayback/gate-level/`,
    document: `${PRODUCTS_DIST_DIR}/products/wayback/gate-level/index.html`,
    performanceMinimum: 0.95,
    accessibilityMinimum: 1,
    resources: { total: 96 * 1024, script: 0 },
    fallback: {
      requiredSelectors: ["header.site-header nav[aria-label]", "main#main", "footer.site-footer a[href]", "main#main section#gate-level-cpu-zoo ul.cards li.card"],
      minimumTextCharacters: 6_000,
      minimumLinks: 80,
      minimumListItems: 40,
      maximumScripts: 0,
    },
  },
  // The package pages (PF-020b): the index, a package with an assurance report (a
  // rung, 18 lanes, a security review), a wide package without one (15 lanes and
  // the "not on the ladder yet" text) and a small one.  The page weight budget is a
  // median of 30 KB; the largest of these is the report-carrying page.
  ...[
    { id: "products-packages-index", path: "products/packages", total: 40 * 1024, selectors: ["main#main section#ledger table", "nav.toc[aria-label] a", "main#main section#lines ul.plain"], text: 3_000 },
    { id: "products-package-ct-compare", path: "products/packages/ct-compare", total: 64 * 1024, selectors: ["main#main section[aria-labelledby=lanes] table", "main#main section[aria-labelledby=ladder] ul", "main#main section[aria-labelledby=pending] ul"], text: 3_000 },
    { id: "products-package-cli-builder", path: "products/packages/cli-builder", total: 48 * 1024, selectors: ["main#main section[aria-labelledby=use] table", "main#main section[aria-labelledby=lanes] table", "main#main section[aria-labelledby=pending] ul"], text: 3_000 },
    { id: "products-package-logic-gates", path: "products/packages/logic-gates", total: 48 * 1024, selectors: ["main#main section[aria-labelledby=use] table", "main#main section[aria-labelledby=lanes] table"], text: 2_000 },
  ].map((page): QualityTarget => ({
    id: page.id,
    route: `${PRODUCTS_ROUTE_PREFIX}${page.path.slice("products/".length)}/`,
    document: `${PRODUCTS_DIST_DIR}/${page.path}/index.html`,
    performanceMinimum: 0.97,
    accessibilityMinimum: 1,
    resources: { total: page.total, script: 0 },
    fallback: {
      requiredSelectors: ["header.site-header nav[aria-label]", "main#main", "footer.site-footer a[href]", ...page.selectors],
      minimumTextCharacters: page.text,
      minimumLinks: 8,
      minimumListItems: 4,
      maximumScripts: 0,
    },
  })),
  ...[
    // Two documentation pages (PF-021): CLI Builder's spec format reference
    // (Markdown sections of a spec, a table and code) and Forme's stage, DAG and
    // capability page (three specs on one page).  Both are about 30-43 KB; the
    // ceiling leaves headroom for the specs to grow.  The generated "Used across
    // the repository" page (76 KB, 353 linked spec files) is not a target: its
    // size puts it at 0.95-0.96, which is the price of linking every file.
    { id: "products-docs-cli-builder-spec-format", path: "products/cli-builder/docs/spec-format", total: 64 * 1024, selectors: ["nav.docs-nav[aria-label]", "nav.doc-toc[aria-label]", "main#main figure.code pre", "main#main div.table-scroll table", "nav.pager a[rel=prev]", "nav.pager a[rel=next]"], text: 6_000 },
    { id: "products-docs-forme-stages", path: "products/forme/docs/stages-dag-capabilities", total: 64 * 1024, selectors: ["nav.docs-nav[aria-label]", "nav.doc-toc[aria-label]", "main#main figure.code pre", "main#main p.doc-source a", "nav.pager a[rel=next]"], text: 6_000 },
    // The prose pages.  The playbook and about ceilings leave about 40% headroom
    // over the built sizes (~27 KB and ~13 KB).  /factory/ and /factory/lessons/
    // carry the generated feeds, so their ceilings are looser; both cap their
    // lists (a compact feed of at most 3 lines x 2 changes and 3 lessons on /factory/, a byte-bounded feed on /factory/now-building/, 60 lessons) because an uncapped
    // lessons list (368 items, ~235 KB) scored 0.81 on performance.
    // The 62 KiB ceiling is the 60 KiB bound the generators prove for /factory/
    // under hostile input (products-site now-building-size.test.ts) plus response
    // headers; the built page is ~54 KB.  It used to be 72 KB, which let the page drift to 0.96 before this
    // size check noticed.
    { id: "factory", path: "factory", total: 62 * 1024, performance: 0.97, selectors: ["main#main section#workflow ol.steps", "main#main section#now-building ul.recent", "main#main table", "main#main figure.chart svg[role=img]"], text: 4_000 },
    // The full "Now building" feed, split off /factory/ so the front page stays under ~53 KB.
    // Its size is bounded by construction (code/sites/products/now-building-budget.ts):
    // at most 10 product lines, 8 newest changes each, 3 product and 3 spec links per
    // change, titles clipped to 120 characters, and a byte budget per list that drops
    // the oldest rows first. The arithmetic:
    //   rows    20 KiB merged + 5 KiB in progress + 7 KiB open PRs   = 32 KiB
    //   chrome  head + sliced CSS, header, footer, lede, stats, group
    //           headings and "and N more" lines (~11 KB measured)    <= 13 KiB
    //   document bound NOW_BUILDING_MAX_BYTES (proved by the products
    //           test now-building-size.test.ts on hostile input)      = 45 KiB
    //   + response headers (< 1 KiB) + 2 KiB for edits to the shared shell and CSS
    //   = 48 KiB (design pass B grew the shared CSS by about 0.7 KB on every page,
    //   so the bound moved from 44 to 45 KiB). The worst case measured 42.7 KB and the real page 38.5 KB on
    //   2026-12-13 (it was 65.8 KB on 2026-12-12 with count caps alone, which forced
    //   the ceiling from 48 to 64 KiB (#21117) and then to 80 KiB (#21266)).
    // products-quality-targets.test.ts keeps this ceiling above the bound.
    { id: "factory-now-building", path: "factory/now-building", total: 48 * 1024, selectors: ["main#main section#now-building ul.recent", "main#main ul.stats"], text: 3_000 },
    { id: "factory-lessons", path: "factory/lessons", total: 128 * 1024, selectors: ["main#main section#recent ol.recent", "main#main section#categories table", "main#main ol.lessons li.lesson"], text: 4_000 },
    { id: "factory-playbook", path: "factory/playbook", total: 48 * 1024, selectors: ["main#main section#went-wrong ol", "main#main pre"], text: 4_000 },
    { id: "about", path: "about", total: 24 * 1024, selectors: ["main#main section#next ul"], text: 1_000 },
  ].map((page: { id: string; path: string; total: number; selectors: string[]; text: number; performance?: number }): QualityTarget => ({
    id: page.id,
    route: `/coding-adventures/${page.path}/`,
    document: `${PRODUCTS_DIST_DIR}/${page.path}/index.html`,
    performanceMinimum: page.performance ?? 0.95,
    accessibilityMinimum: 1,
    resources: { total: page.total, script: 0 },
    fallback: {
      requiredSelectors: ["header.site-header nav[aria-label]", "main#main", "footer.site-footer a[href]", ...page.selectors],
      minimumTextCharacters: page.text,
      minimumLinks: 8,
      minimumListItems: 8,
      maximumScripts: 0,
    },
  })),
] as const;

/**
 * The loopback mounts: each owned directory at its real GitHub Pages prefix.
 * `canonicalRoot` is the realpath of the built site (`PRODUCTS_DIST_DIR`).
 * Nothing else is mounted, so a request outside the three directories is refused.
 */
export function productsMounts(canonicalRoot: string): readonly StaticMount[] {
  return PRODUCTS_OWNED_DIRS.map(dir => ({ routePrefix: `/coding-adventures/${dir}/`, root: `${canonicalRoot}/${dir}` }));
}
