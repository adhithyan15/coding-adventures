import { describe, expect, it } from "vitest";
import { DEPLOYED_ROUTES } from "./claims.ts";
import {
  LIVE_ORIGIN,
  assertPlanTouchesOnlyProducts,
  extractPlan,
  liveUrls,
  loadPreservedRoutes,
  parseRouteList,
} from "./route-preservation.ts";

const goodPlan = {
  status: "success",
  files: {
    "products/index.html": { action: "create" },
    "products/kiln/index.html": { action: "update" },
  },
  summary: { created: 1, updated: 1, skipped: 0, deleted: 0, failed: 0 },
};

describe("preserved route list", () => {
  it("holds the PF00 5.1 routes, all of which the claims lint treats as deployed", () => {
    const routes = loadPreservedRoutes();
    expect(routes).toHaveLength(22);
    expect(routes).toEqual(expect.arrayContaining(["/", "/blog/index.html", "/blog/rss.xml", "/human-languages/books/"]));
    for (const route of routes) expect(DEPLOYED_ROUTES).toContain(route);
  });
  it("parses comments and blanks and builds live URLs", () => {
    const routes = parseRouteList("# c\n\n/a/\r\n  /b/index.html  \n");
    expect(routes).toEqual(["/a/", "/b/index.html"]);
    expect(liveUrls(routes)).toEqual([`${LIVE_ORIGIN}/a/`, `${LIVE_ORIGIN}/b/index.html`]);
  });
  it("rejects absolute URLs, traversal, products routes, duplicates and empty lists", () => {
    expect(() => parseRouteList("https://evil.example/")).toThrow(/site-relative/);
    expect(() => parseRouteList("/a/../b/")).toThrow(/escapes/);
    expect(() => parseRouteList("/products/kiln/")).toThrow(/products deploy/);
    expect(() => parseRouteList("/a/\n/a/")).toThrow(/duplicate/);
    expect(() => parseRouteList("# nothing\n")).toThrow(/no routes/);
    expect(() => parseRouteList("/a b/")).toThrow(/site-relative/);
  });
});

describe("dry-run assertion", () => {
  it("accepts a plan that touches only products/", () => {
    expect(assertPlanTouchesOnlyProducts(goodPlan)).toEqual([]);
  });
  it("fails on updates, deletes and creates outside products/", () => {
    const bad = {
      ...goodPlan,
      files: { ...goodPlan.files, "blog/index.html": { action: "update" }, "lattice/x.html": { action: "delete" } },
      summary: { ...goodPlan.summary, deleted: 1 },
    };
    const problems = assertPlanTouchesOnlyProducts(bad);
    expect(problems.join("\n")).toMatch(/blog\/index.html.*outside products/);
    expect(problems.join("\n")).toMatch(/lattice\/x.html.*outside products/);
    expect(problems.join("\n")).toMatch(/deleted=1/);
  });
  it("fails on deletes inside products/, failed files, bad status and malformed plans", () => {
    expect(assertPlanTouchesOnlyProducts({ ...goodPlan, files: { "products/a": { action: "delete" } } }).join()).toMatch(/deletes products\/a/);
    expect(assertPlanTouchesOnlyProducts({ ...goodPlan, summary: { deleted: 0, failed: 2 } }).join()).toMatch(/failed=2/);
    expect(assertPlanTouchesOnlyProducts({ ...goodPlan, status: "failed" }).join()).toMatch(/status/);
    expect(assertPlanTouchesOnlyProducts({ ...goodPlan, files: { "../x": { action: "create" } } }).join()).toMatch(/outside/);
    expect(assertPlanTouchesOnlyProducts({})).toEqual(["plan has no files table"]);
    expect(assertPlanTouchesOnlyProducts(null)).toEqual(["plan has no files table"]);
  });
  it("extracts the plan from output with npm banner lines", () => {
    const out = `\n> banner\n\n${JSON.stringify(goodPlan)}\n`;
    expect(extractPlan(out)).toEqual(goodPlan);
    expect(() => extractPlan("no json")).toThrow(/no JSON/);
    expect(() => extractPlan("{ nope")).toThrow(/not valid JSON/);
  });
});
