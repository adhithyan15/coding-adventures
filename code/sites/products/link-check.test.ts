/**
 * link-check.test.ts — the link checker (PF-021): it finds the breakage it is
 * meant to find in a small fixture site, and the real built site has none.
 * The real-site check runs inside product-build.test.ts (it needs a clean
 * build, which that file owns) and inside verify.ts after every build.
 */

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { checkLinks, productsLinkOptions } from "./link-check.ts";

const root = mkdtempSync(join(tmpdir(), "link-check-"));
afterAll(() => rmSync(root, { recursive: true, force: true }));

function page(path: string, body: string): void {
  mkdirSync(dirname(join(root, path)), { recursive: true });
  writeFileSync(join(root, path), `<!DOCTYPE html><html><body>${body}</body></html>`);
}

const options = { base: "/coding-adventures", ownedDirs: ["products", "about"], preservedRoutes: ["/eniac/", "/blog/index.html"] };
const B = "/coding-adventures";

page("products/index.html", `
  <h2 id="top">T</h2>
  <a href="${B}/products/a/">ok dir</a>
  <a href="${B}/products/a/#sec">ok fragment</a>
  <a href="${B}/products/a/#nope">bad fragment</a>
  <a href="${B}/products/missing/">missing page</a>
  <a href="${B}/about/">ok about</a>
  <a href="#top">ok same page</a>
  <a href="#absent">bad same page</a>
  <a href="${B}/eniac/">preserved</a>
  <a href="${B}/blog/some-post.html">under a preserved tree</a>
  <a href="${B}/unknown-site/">not owned, not preserved</a>
  <a href="/elsewhere/">outside the base</a>
  <a href="relative.html">relative</a>
  <a href="https://example.com/x">external, not fetched</a>
  <a href="mailto:a@example.com">mail</a>
  <a data-x="y" href="${B}/products/a/#a&amp;b">entity fragment</a>`);
page("products/a/index.html", `<h2 id="sec">S</h2><h2 id="a&amp;b">x</h2>`);
page("about/index.html", `<a href="${B}/products/">back</a>`);
writeFileSync(join(root, "products/build-report.json"), "{}");

describe("link checker", () => {
  const report = checkLinks(root, options);
  it("counts pages and classifies links", () => {
    expect(report.pages).toBe(3);
    expect(report.external).toBe(1);
    expect(report.otherSite).toBe(3);           // eniac, blog post, unknown-site (the last one is a problem)
  });
  it("reports exactly the broken links", () => {
    expect(report.problems).toEqual([
      `products/index.html: ${B}/products/a/#nope (no id "nope" in products/a/index.html)`,
      `products/index.html: ${B}/products/missing/ (no emitted file products/missing/index.html)`,
      `products/index.html: #absent (no such id on this page)`,
      `products/index.html: ${B}/unknown-site/ (a route this deploy neither owns nor preserves)`,
      `products/index.html: /elsewhere/ (outside /coding-adventures)`,
      `products/index.html: relative.html (relative links are not used on this site)`,
    ]);
  });
  it("accepts the clean subset", () => {
    page("products/clean/index.html", `<a href="${B}/about/">x</a><a href="${B}/products/a/#sec">y</a>`);
    const only = mkdtempSync(join(tmpdir(), "link-check-clean-"));
    mkdirSync(join(only, "about"), { recursive: true });
    writeFileSync(join(only, "about/index.html"), `<a href="${B}/about/">self</a>`);
    expect(checkLinks(only, options).problems).toEqual([]);
    rmSync(only, { recursive: true, force: true });
  });
  it("has the products site's own options: owned dirs, preserved routes and pending wayback demos", () => {
    const real = productsLinkOptions(resolve(import.meta.dirname));
    expect(real.ownedDirs).toEqual(["products", "factory", "about"]);
    expect(real.preservedRoutes).toContain("/eniac/");
    expect(real.preservedRoutes).toContain("/visicalc/");
  });
});
