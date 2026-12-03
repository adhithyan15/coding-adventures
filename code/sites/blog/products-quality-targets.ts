/**
 * Web-quality targets for the Forme-generated products site (PF00 §5.4 gate 1).
 *
 * This reuses the FM-B070 harness in `release-web-quality.ts` unchanged: the
 * same median-of-five Lighthouse audit (`LIGHTHOUSE_SAMPLE_COUNT`), the same
 * strict Content-Security-Policy on the loopback server, the same no-script
 * fallback inspection.  Only the mount and the targets differ.  The products
 * site must already be built (`cd ../products && npm run build:clean`).
 *
 * Budgets, set from the built pages (catalog ~20 KB, product page ~14-18 KB):
 *   - accessibility exactly 1.00 on every sample, performance median >= 0.95;
 *   - total transfer ceilings with headroom for growth, zero script bytes;
 *   - the initial DOM (no JavaScript at all) already holds the content.
 */
import type { QualityTarget, StaticMount } from "./web-quality.js";

/** Public URL prefix of the products pages on GitHub Pages. */
export const PRODUCTS_ROUTE_PREFIX = "/coding-adventures/products/";
/** Directory, relative to this package, that holds the built `products/` tree. */
export const PRODUCTS_DIST_DIR = "../products/dist/products";
/** Where the retained summary goes (inside this package's `dist/`). */
export const PRODUCTS_SUMMARY_FILE = "dist/.forme-products-web-quality.json";

export const productsTargets: readonly QualityTarget[] = [
  {
    id: "products-catalog",
    route: PRODUCTS_ROUTE_PREFIX,
    document: `${PRODUCTS_DIST_DIR}/index.html`,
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
    document: `${PRODUCTS_DIST_DIR}/kiln/index.html`,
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
] as const;

/** The loopback mount: the products tree at its real GitHub Pages prefix. */
export function productsMounts(canonicalRoot: string): readonly StaticMount[] {
  return [{ routePrefix: PRODUCTS_ROUTE_PREFIX, root: canonicalRoot }];
}
