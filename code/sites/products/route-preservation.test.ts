import { describe, expect, it } from "vitest";
import { DEPLOYED_ROUTES } from "./claims.ts";
import {
  LIVE_ORIGIN,
  assertPlanTouchesOnlyOwnedRoutes,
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
    "factory/index.html": { action: "create" },
    "factory/lessons/index.html": { action: "create" },
    "products/wayback/index.html": { action: "create" },
    "about/index.html": { action: "create" },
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
    expect(() => parseRouteList("/factory/")).toThrow(/products deploy/);
    expect(() => parseRouteList("/about/")).toThrow(/products deploy/);
    expect(() => parseRouteList("/a/\n/a/")).toThrow(/duplicate/);
    expect(() => parseRouteList("# nothing\n")).toThrow(/no routes/);
    expect(() => parseRouteList("/a b/")).toThrow(/site-relative/);
  });
});

describe("dry-run assertion", () => {
  it("accepts a plan that touches only products/, factory/ and about/", () => {
    expect(assertPlanTouchesOnlyOwnedRoutes(goodPlan)).toEqual([]);
  });
  it("fails on updates, deletes and creates outside the owned routes", () => {
    const bad = {
      ...goodPlan,
      files: { ...goodPlan.files, "blog/index.html": { action: "update" }, "lattice/x.html": { action: "delete" } },
      summary: { ...goodPlan.summary, deleted: 1 },
    };
    const problems = assertPlanTouchesOnlyOwnedRoutes(bad);
    expect(problems.join("\n")).toMatch(/blog\/index.html.*outside the owned routes/);
    expect(problems.join("\n")).toMatch(/lattice\/x.html.*outside the owned routes/);
    expect(problems.join("\n")).toMatch(/deleted=1/);
  });
  it("fails on deletes inside products/, failed files, bad status and malformed plans", () => {
    expect(assertPlanTouchesOnlyOwnedRoutes({ ...goodPlan, files: { "products/a": { action: "delete" } } }).join()).toMatch(/deletes products\/a/);
    expect(assertPlanTouchesOnlyOwnedRoutes({ ...goodPlan, summary: { deleted: 0, failed: 2 } }).join()).toMatch(/failed=2/);
    expect(assertPlanTouchesOnlyOwnedRoutes({ ...goodPlan, status: "failed" }).join()).toMatch(/status/);
    expect(assertPlanTouchesOnlyOwnedRoutes({ ...goodPlan, files: { "../x": { action: "create" } } }).join()).toMatch(/outside/);
    expect(assertPlanTouchesOnlyOwnedRoutes({ ...goodPlan, files: { "factory-evil/x.html": { action: "create" }, "aboutus/x": { action: "create" } } }).join("\n")).toMatch(/factory-evil.*\n.*aboutus/);
    expect(assertPlanTouchesOnlyOwnedRoutes({})).toEqual(["plan has no files table"]);
    expect(assertPlanTouchesOnlyOwnedRoutes(null)).toEqual(["plan has no files table"]);
  });
  it("extracts the plan from output with npm banner lines", () => {
    const out = `\n> banner\n\n${JSON.stringify(goodPlan)}\n`;
    expect(extractPlan(out)).toEqual(goodPlan);
    expect(() => extractPlan("no json")).toThrow(/no JSON/);
    expect(() => extractPlan("{ nope")).toThrow(/not valid JSON/);
  });
});
