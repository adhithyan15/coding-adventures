/**
 * PF02 "Diagnostics and negative controls": the REAL audit (real Chrome, real
 * request interception) over hand-written fixtures that share nothing with any
 * page producer.  Each fixture must trigger exactly the finding it exists to
 * prove; the clean fixture must pass.  If the gate stopped detecting one of
 * these defects, this test fails.
 *
 * Needs a browser: set CHROME_PATH to an absolute Chrome path.  Without it the
 * tests are SKIPPED and a NOT_RUN notice is printed - they are never reported
 * as passing.
 */
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it, beforeAll, afterAll } from "vitest";
import { createNodeHost, createPlaywrightDriver, runAudit, type BrowserDriver } from "./responsive-audit.js";
import { AUDIT_CONTEXTS, type FindingKind, type Report, type RouteResult } from "./responsive-audit-core.js";
import { BAD_DIAGRAM_CAPTION_HTML } from "./responsive-caption-fixture.js";

const chromePath = process.env.CHROME_PATH;
const haveChrome = chromePath !== undefined && chromePath !== "";
if (!haveChrome) {
  console.warn("PF02a negative controls: NOT_RUN - CHROME_PATH is not set; these tests are skipped, not passed.");
}

const fixtureDir = (name: string): string => fileURLToPath(new URL(`./fixtures/responsive/${name}/site`, import.meta.url));
const manifestPath = (name: string): string => fileURLToPath(new URL(`./fixtures/responsive/${name}/manifest.json`, import.meta.url));

const PAGES = ["clean", "wide-child", "clipped", "missing-css", "narrow-nav", "small-text", "zoom-disabled", "scroll-region", "dark-only-overflow"] as const;

describe.skipIf(!haveChrome)("responsive audit negative controls (real Chrome)", () => {
  let driver: BrowserDriver;
  let report: Report;
  const route = (name: string): RouteResult => {
    const found = report.routes.find((r) => r.url === `/coding-adventures/${name}/`);
    if (found === undefined) throw new Error(`fixture route ${name} was not audited`);
    return found;
  };
  const kinds = (name: string): FindingKind[] => Object.keys(route(name).counts) as FindingKind[];

  beforeAll(async () => {
    driver = await createPlaywrightDriver(chromePath!);
    report = await runAudit({ mounts: PAGES.map((name) => ({ dir: fixtureDir(name), dest: name })), allowMissingManifest: true, bounds: { concurrency: 2 } }, createNodeHost(), driver);
  }, 120_000);
  afterAll(async () => {
    await driver?.close();
  });

  it("audits every fixture at every width with the browser identified", () => {
    expect(report.routes).toHaveLength(PAGES.length);
    for (const result of report.routes) {
      expect(result.widthsAudited).toEqual([320, 360, 390, 768, 1280]);
      const expectedCoverage = Object.fromEntries(AUDIT_CONTEXTS.map((context) => [context.id, context.viewports.map(({ width, height }) => `${width}x${height}`)]));
      expect(result.coverage).toEqual(expectedCoverage);
      expect(result.coverageIssues).toEqual([]);
    }
    expect(report.browser?.version).toMatch(/^\d+\./);
    expect(report.verdict).toBe("FAIL");
  });

  it("passes the clean fixture with no findings at all (skip link, scroll region, long URL included)", () => {
    expect(route("clean").status).toBe("audited");
    expect(route("clean").counts).toEqual({});
  });

  it("detects a wide uncontained child, and attributes the page overflow", () => {
    const wide = route("wide-child");
    expect(kinds("wide-child")).toEqual(expect.arrayContaining(["uncontained", "page-overflow"]));
    expect(wide.evidenceCounts.uncontained?.["light-portrait@320x800"]).toBe(1);
    expect(wide.evidenceCounts["page-overflow"]?.["light-portrait@320x800"]).toBe(1);
    expect(wide.evidenceCounts["page-overflow"]?.["light-portrait@1280x1600"]).toBeUndefined(); // 900px fits a desktop
    expect(wide.findings.find((f) => f.kind === "uncontained")!.detail.selector).toMatch(/div\.wide/);
    expect(wide.findings.find((f) => f.kind === "page-overflow")!.detail.attributed).toBe(true);
  });

  it("detects content clipped by an overflow:hidden ancestor, even inside the viewport", () => {
    const clipped = route("clipped");
    expect(clipped.evidenceCounts.clipped?.["light-portrait@1280x1600"]).toBe(1);
    expect(clipped.evidenceCounts.clipped?.["light-portrait@320x800"]).toBe(1);
    expect(clipped.findings[0]!.detail.by).toMatch(/div\.frame/);
    expect(clipped.counts["page-overflow"]).toBeUndefined();
  });

  it("detects a missing stylesheet and records the unexpected request", () => {
    const css = route("missing-css");
    expect(css.counts["stylesheet-missing"]).toEqual({ "320": 1 });
    expect(css.counts["unexpected-request"]).toBeDefined();
    expect(report.unexpectedRequests.some((url) => url.endsWith("/coding-adventures/missing-css/absent-styles.css"))).toBe(true);
  });

  it("detects an unusable narrow navigation (wider than the phone viewport)", () => {
    const nav = route("narrow-nav");
    expect(nav.evidenceCounts.uncontained?.["light-portrait@320x800"]).toBeGreaterThan(0);
    expect(nav.evidenceCounts["page-overflow"]?.["light-portrait@320x800"]).toBe(1);
    expect(nav.findings.find((f) => f.kind === "uncontained")!.detail.selector).toMatch(/nav/);
    expect(nav.counts["page-overflow"]?.["1280"]).toBeUndefined();
  });

  it("detects unreadable text: tiny font and text shrunk by a transform", () => {
    const small = route("small-text");
    expect(small.evidenceCounts["small-text"]?.["light-portrait@320x800"]).toBe(2);
    const rendered = small.findings.filter((f) => f.kind === "small-text" && f.context === "light-portrait").map((f) => f.detail.rendered);
    expect(rendered).toEqual(expect.arrayContaining([9, 6.4]));
  });

  it("rejects 12px diagram captions using the 16px figure-only floor", async () => {
    const dir = mkdtempSync(join(tmpdir(), "forme-responsive-caption-"));
    try {
      writeFileSync(join(dir, "index.html"), BAD_DIAGRAM_CAPTION_HTML);
      const captionReport = await runAudit({ mounts: [{ dir, dest: "diagram-caption" }], allowMissingManifest: true, bounds: { concurrency: 1 } }, createNodeHost(), driver);
      const captionRoute = captionReport.routes.find((result) => result.url === "/coding-adventures/diagram-caption/");
      expect(captionReport.verdict).toBe("FAIL");
      expect(captionRoute?.evidenceCounts["small-text"]?.["light-portrait@320x800"]).toBe(2);
      const captionFindings = captionRoute!.findings.filter((finding) => finding.kind === "small-text" && finding.context === "light-portrait" && finding.width === 320);
      expect(captionFindings).toHaveLength(2);
      expect(captionFindings.map((finding) => finding.detail)).toEqual(expect.arrayContaining([
        expect.objectContaining({ rendered: 12, minimum: 16, selector: expect.stringContaining("figure.diagram") }),
        expect.objectContaining({ rendered: 12, minimum: 16, selector: expect.stringContaining("figure.diagram") }),
      ]));
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  }, 60_000);

  it("detects disabled zoom", () => {
    expect(route("zoom-disabled").counts["zoom-disabled"]).toEqual({ "320": 2 });
  });

  it("detects a dark-theme-only narrow overflow the light baseline cannot see", () => {
    const dark = route("dark-only-overflow");
    expect(dark.counts["page-overflow"]?.["320"]).toBe(1);
    expect(dark.evidenceCounts["page-overflow"]?.["dark-portrait@320x800"]).toBe(1);
    expect(dark.evidenceCounts["page-overflow"]?.["light-portrait@320x800"]).toBeUndefined();
    expect(dark.findings.some((finding) => finding.kind === "page-overflow" && finding.context === "dark-portrait")).toBe(true);
  });

  it("detects a scroll region without keyboard access or a name, and spares the accessible one", () => {
    const region = route("scroll-region");
    expect(region.evidenceCounts["scroll-region-inaccessible"]?.["light-portrait@320x800"]).toBe(1);
    const details = region.findings.filter((f) => f.kind === "scroll-region-inaccessible" && f.context === "light-portrait");
    expect(details[0]!.detail).toMatchObject({ selector: expect.stringMatching(/pre#bad/), focusable: false, named: false });
    expect(details.some((f) => String(f.detail.selector).includes("#good"))).toBe(false);
  });

  it("serves nothing but the fixtures: no request left the artifact except the ones it reports", () => {
    expect(report.unexpectedRequests).toEqual([expect.stringContaining("absent-styles.css")]);
  });
});

describe.skipIf(!haveChrome)("deploy-manifest negative controls (real Chrome)", () => {
  let driver: BrowserDriver;
  beforeAll(async () => {
    driver = await createPlaywrightDriver(chromePath!);
  }, 60_000);
  afterAll(async () => {
    await driver?.close();
  });

  it("an omitted route is INCOMPLETE and named", async () => {
    const report = await runAudit({ mounts: [{ dir: fixtureDir("omitted-route"), dest: "", manifest: manifestPath("omitted-route") }] }, createNodeHost(), driver);
    expect(report.verdict).toBe("INCOMPLETE");
    expect(report.reconciliation[0]!.missingFromAudit).toEqual(["gone/index.html"]);
    expect(report.summary.blockingFindings).toBe(0);
    expect(report.verdictReasons.join()).toMatch(/in the manifest but not audited/);
  }, 60_000);

  it("the clean fixture reconciles against its manifest and the verdict is PASS", async () => {
    const report = await runAudit({ mounts: [{ dir: fixtureDir("clean"), dest: "", manifest: manifestPath("clean") }] }, createNodeHost(), driver);
    expect(report.reconciliation[0]).toMatchObject({ manifest: "reconciled", ok: true });
    expect(report.verdict).toBe("PASS");
    expect(report.statesNotRun.length).toBeGreaterThan(0);
  }, 60_000);
});
