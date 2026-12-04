import { existsSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { parseSuite } from "./release-web-quality.js";
import {
  PRODUCTS_DIST_DIR,
  PRODUCTS_ROUTE_PREFIX,
  PRODUCTS_SUMMARY_FILE,
  productsMounts,
  productsTargets,
} from "./products-quality-targets.js";
import {
  LIGHTHOUSE_SAMPLE_COUNT,
  inspectStaticFallback,
  resolveStaticRequest,
} from "./web-quality.js";

describe("products web-quality targets", () => {
  it("hold the PF00 budgets: accessibility 1.0, performance 0.95, no script bytes", () => {
    expect(productsTargets.map(target => target.id)).toEqual(["products-catalog", "products-kiln"]);
    for (const target of productsTargets) {
      expect(target.accessibilityMinimum).toBe(1);
      expect(target.performanceMinimum).toBeGreaterThanOrEqual(0.95);
      expect(target.resources.script).toBe(0);
      expect(target.resources.total).toBeGreaterThan(0);
      expect(target.fallback.maximumScripts).toBe(0);
      expect(target.route.startsWith(PRODUCTS_ROUTE_PREFIX)).toBe(true);
      expect(target.document.startsWith(`${PRODUCTS_DIST_DIR}/`)).toBe(true);
    }
  });

  it("uses the shared harness: odd median-of-five sample count and a separate summary file", () => {
    expect(LIGHTHOUSE_SAMPLE_COUNT).toBe(5);
    expect(PRODUCTS_SUMMARY_FILE).not.toBe("dist/.forme-web-quality.json");
  });

  it("mounts only the products tree and refuses every other prefix", () => {
    const mounts = productsMounts("/srv/products");
    expect(resolveStaticRequest("GET", `${PRODUCTS_ROUTE_PREFIX}kiln/`, mounts)).toBe(
      resolve("/srv/products", "kiln/index.html"),
    );
    expect(() => resolveStaticRequest("GET", "/coding-adventures/blog/", mounts)).toThrow();
    expect(() => resolveStaticRequest("GET", `${PRODUCTS_ROUTE_PREFIX}../secret`, mounts)).toThrow();
  });

  it("parses the suite argument, defaulting to the release suite", () => {
    expect(parseSuite([])).toBe("release");
    expect(parseSuite(["release"])).toBe("release");
    expect(parseSuite(["products"])).toBe("products");
    expect(() => parseSuite(["../etc"])).toThrow(/unknown web-quality suite/);
  });

  const built = resolve(import.meta.dirname, PRODUCTS_DIST_DIR);
  it.skipIf(!existsSync(resolve(built, "index.html")))(
    "are satisfied by the built products site's script-free initial DOM",
    async () => {
      for (const target of productsTargets) {
        const html = await readFile(resolve(import.meta.dirname, target.document), "utf8");
        expect(inspectStaticFallback(html, target).diagnostics).toEqual([]);
      }
    },
  );
});
