/**
 * Unit tests for the pure PF02a core: inventory, mapping, reconciliation,
 * findings, policy, verdict, bounds.  No browser, no filesystem.
 */
import { describe, expect, it } from "vitest";
import {
  AUDIT_WIDTHS,
  AUDIT_CONTEXTS,
  DEFAULT_BOUNDS,
  FINDING_KINDS,
  FINDING_POLICY,
  STATES_NOT_RUN,
  buildInventory,
  buildReport,
  contextMatrixProblems,
  buildServeIndex,
  decideVerdict,
  enforceReportBudget,
  finalizeRoute,
  isSafeRelativePath,
  lookupRequest,
  mountPrefix,
  newRouteResult,
  parseManifestHtmlEntries,
  policyProblems,
  reconcile,
  recordFinding,
  recordLoadError,
  recordProbe,
  reportBytes,
  routeUrlPath,
  sanitizeDetail,
  sha256Base64,
  sha256Hex,
  summarize,
  type FindingKind,
  type Mount,
  type MountReconciliation,
  type PolicyEntry,
  type RouteIdentity,
  type RouteResult,
} from "./responsive-audit-core.js";

const bytes = (text: string): Uint8Array => new TextEncoder().encode(text);
const mount: Mount = { id: "root", prefix: "/coding-adventures/" };
const bounds = { ...DEFAULT_BOUNDS, maxDetailsPerKindPerRoute: 2 };

function identity(relativePath: string, text = relativePath): RouteIdentity {
  const b = bytes(text);
  return { mount: "root", relativePath, url: routeUrlPath(mount.prefix, relativePath), sha256: sha256Hex(b), sha256Base64: sha256Base64(b), sizeBytes: b.length };
}

function audited(relativePath: string): RouteResult {
  const route = newRouteResult(identity(relativePath));
  for (const context of AUDIT_CONTEXTS) {
    for (const viewport of context.viewports) recordProbe(route, viewport.width, { findings: [], counts: {} }, bounds, context.id, viewport.height);
  }
  return finalizeRoute(route, AUDIT_WIDTHS, AUDIT_CONTEXTS);
}

function baselineOnly(relativePath: string): RouteResult {
  const route = newRouteResult(identity(relativePath));
  for (const viewport of AUDIT_CONTEXTS[0]!.viewports) recordProbe(route, viewport.width, { findings: [], counts: {} }, bounds, "light-portrait", viewport.height);
  return finalizeRoute(route, AUDIT_WIDTHS, [AUDIT_CONTEXTS[0]!]);
}

const okRecon: MountReconciliation = { mount: "root", manifest: "reconciled", missingFromAudit: [], notInManifest: [], hashMismatch: [], ok: true };

function verdictOf(routes: RouteResult[], over: Partial<Parameters<typeof decideVerdict>[0]> = {}) {
  return decideVerdict({ routes, reconciliations: [okRecon], policy: FINDING_POLICY, widths: AUDIT_WIDTHS, browserVersion: "158.0.0.0", rejected: [], ...over });
}

describe("mounts and URL mapping", () => {
  it("builds prefixes under the project-page base", () => {
    expect(mountPrefix("")).toBe("/coding-adventures/");
    expect(mountPrefix("products")).toBe("/coding-adventures/products/");
    expect(mountPrefix("/a/b/")).toBe("/coding-adventures/a/b/");
  });
  it.each(["..", "a/../b", "a\\b", "a%2e", "a?b", "a#b"])("rejects unsafe destination %s", (dest) => {
    expect(() => mountPrefix(dest)).toThrow(/unsafe/);
  });
  it("accepts only relative paths that stay inside the mount", () => {
    expect(isSafeRelativePath("a/b.html")).toBe(true);
    for (const bad of ["", "/a.html", "../a.html", "a/../b.html", "a//b.html", "a\\b.html", "a\0.html", "./a.html"]) expect(isSafeRelativePath(bad)).toBe(false);
  });
  it("publishes index.html at its directory", () => {
    expect(routeUrlPath("/coding-adventures/", "index.html")).toBe("/coding-adventures/");
    expect(routeUrlPath("/coding-adventures/", "products/kiln/index.html")).toBe("/coding-adventures/products/kiln/");
    expect(routeUrlPath("/coding-adventures/", "blog/post.html")).toBe("/coding-adventures/blog/post.html");
  });
});

describe("inventory", () => {
  it("makes every html file a route, bound to its bytes, sorted by URL", () => {
    const inventory = buildInventory(
      mount,
      [
        { relativePath: "b/index.html", bytes: bytes("B") },
        { relativePath: "a.html", bytes: bytes("A") },
        { relativePath: "style.css", bytes: bytes("x") },
        { relativePath: "UPPER.HTML", bytes: bytes("U") },
      ],
      1000,
    );
    expect(inventory.routes.map((r) => r.url)).toEqual(["/coding-adventures/UPPER.HTML", "/coding-adventures/a.html", "/coding-adventures/b/"]);
    expect(inventory.routes[1]!.sha256).toBe(sha256Hex(bytes("A")));
    expect(inventory.routes[1]!.sha256Base64).toBe(sha256Base64(bytes("A")));
    expect(inventory.routes[1]!.sizeBytes).toBe(1);
    expect(inventory.rejected).toEqual([]);
  });
  it("changes the hash when one byte changes", () => {
    const a = buildInventory(mount, [{ relativePath: "a.html", bytes: bytes("<p>1") }], 1000).routes[0]!;
    const b = buildInventory(mount, [{ relativePath: "a.html", bytes: bytes("<p>2") }], 1000).routes[0]!;
    expect(a.sha256).not.toBe(b.sha256);
  });
  it("rejects unsafe paths and oversized files instead of dropping them silently", () => {
    const inventory = buildInventory(mount, [{ relativePath: "../x.html", bytes: bytes("x") }, { relativePath: "big.html", bytes: bytes("xxxxxx") }], 3);
    expect(inventory.routes).toEqual([]);
    expect(inventory.rejected.map((r) => r.relativePath)).toEqual(["../x.html", "big.html"]);
  });
});

describe("serve index", () => {
  const index = buildServeIndex([
    { mount, relativePaths: ["index.html", "assets/a b.css", "x/index.html", "../evil.html"] },
    { mount: { id: "p", prefix: "/coding-adventures/p/" }, relativePaths: ["index.html"] },
  ]);
  it("serves listed files, directory indexes and percent-encoded names", () => {
    expect(lookupRequest(index, "/coding-adventures/")).toEqual({ mount: "root", relativePath: "index.html" });
    expect(lookupRequest(index, "/coding-adventures/index.html")).toEqual({ mount: "root", relativePath: "index.html" });
    expect(lookupRequest(index, "/coding-adventures/x/")).toEqual({ mount: "root", relativePath: "x/index.html" });
    expect(lookupRequest(index, "/coding-adventures/assets/a%20b.css")).toEqual({ mount: "root", relativePath: "assets/a b.css" });
    expect(lookupRequest(index, "/coding-adventures/p/")).toEqual({ mount: "p", relativePath: "index.html" });
  });
  it("answers nothing for unlisted, traversing or malformed paths", () => {
    expect(lookupRequest(index, "/coding-adventures/missing.css")).toBeNull();
    expect(lookupRequest(index, "/coding-adventures/../evil.html")).toBeNull();
    expect(lookupRequest(index, "/etc/passwd")).toBeNull();
    expect(lookupRequest(index, "/coding-adventures/%E0%A4%A")).toBeNull();
  });
  it("treats two mounts claiming one URL as a configuration error", () => {
    expect(() => buildServeIndex([{ mount, relativePaths: ["a.html"] }, { mount: { id: "other", prefix: mount.prefix }, relativePaths: ["a.html"] }])).toThrow(/claimed by both/);
  });
  it("allows the same file listed twice", () => {
    expect(() => buildServeIndex([{ mount, relativePaths: ["a.html", "a.html"] }])).not.toThrow();
  });
});

describe("manifest reconciliation", () => {
  const routes = [identity("index.html", "I"), identity("a/index.html", "A")];
  it("parses the html entries of a Forme manifest", () => {
    const entries = parseManifestHtmlEntries(JSON.stringify({ files: { "b.css": { sha256: "x" }, "z.html": { sha256: "s" }, "a.html": {} } }));
    expect(entries).toEqual([{ path: "a.html" }, { path: "z.html", sha256: "s" }]);
  });
  it.each(["not json", "[]", "null", JSON.stringify({}), JSON.stringify({ files: [] })])("refuses an unreadable manifest %s", (text) => {
    expect(() => parseManifestHtmlEntries(text)).toThrow();
  });
  it("reconciles identical inventories", () => {
    const result = reconcile(routes, [{ path: "index.html", sha256: routes[0]!.sha256Base64 }, { path: "a/index.html" }]);
    expect(result).toEqual({ missingFromAudit: [], notInManifest: [], hashMismatch: [], ok: true });
  });
  it("names the omitted route", () => {
    const result = reconcile(routes, [{ path: "index.html" }, { path: "a/index.html" }, { path: "gone.html" }]);
    expect(result.missingFromAudit).toEqual(["gone.html"]);
    expect(result.ok).toBe(false);
  });
  it("names an audited page the manifest does not know and a changed page", () => {
    const result = reconcile(routes, [{ path: "index.html", sha256: "AAAA" }]);
    expect(result.notInManifest).toEqual(["a/index.html"]);
    expect(result.hashMismatch).toEqual(["index.html"]);
    expect(result.ok).toBe(false);
  });
});

describe("policy", () => {
  it("covers every kind and blocks every kind today", () => {
    expect(policyProblems(FINDING_POLICY)).toEqual([]);
    for (const kind of FINDING_KINDS) expect(FINDING_POLICY[kind].blocking).toBe(true);
  });
  it("requires a written reason for a reported-only kind", () => {
    const relaxed = { ...FINDING_POLICY, "small-text": { blocking: false } } as Record<string, PolicyEntry>;
    expect(policyProblems(relaxed)).toEqual(["small-text is reported-only without a written reason"]);
    expect(policyProblems({ ...relaxed, "small-text": { blocking: false, reason: "  " } })).toHaveLength(1);
    expect(policyProblems({ ...relaxed, "small-text": { blocking: false, reason: "tracked in #1" } })).toEqual([]);
  });
  it("reports a missing kind", () => {
    const partial: Record<string, PolicyEntry> = { ...FINDING_POLICY };
    delete partial["clipped"];
    expect(policyProblems(partial)).toEqual(["policy has no entry for clipped"]);
  });
});

describe("findings and bounds", () => {
  it("keeps exact counts while capping details per kind", () => {
    const route = newRouteResult(identity("a.html"));
    for (let i = 0; i < 5; i += 1) recordFinding(route, "uncontained", 320, { selector: `s${i}` }, bounds);
    expect(route.counts.uncontained).toEqual({ "320": 5 });
    expect(route.findings).toHaveLength(2);
    expect(route.droppedDetails).toBe(3);
  });
  it("can count without recording detail", () => {
    const route = newRouteResult(identity("a.html"));
    recordFinding(route, "clipped", 360, { a: 1 }, bounds, true);
    expect(route.counts.clipped).toEqual({ "360": 1 });
    expect(route.findings).toEqual([]);
  });
  it("folds probe output: counts from the probe stay exact beyond the details it sent", () => {
    const route = newRouteResult(identity("a.html"));
    recordProbe(route, 320, { findings: [{ kind: "small-text", selector: "p", fontSize: 9 }, { kind: "bogus", x: 1 }], counts: { "small-text": 40, bogus: 3 } }, bounds);
    expect(route.counts["small-text"]).toEqual({ "320": 40 });
    expect(route.counts).not.toHaveProperty("bogus");
    expect(route.findings).toEqual([{ kind: "small-text", context: "light-portrait", width: 320, height: 800, detail: { selector: "p", fontSize: 9 } }]);
    expect(route.widthsAudited).toEqual([320]);
  });
  it("never under-reports when the probe lists details but forgets the count", () => {
    const route = newRouteResult(identity("a.html"));
    recordProbe(route, 320, { findings: [{ kind: "clipped", selector: "a" }, { kind: "clipped", selector: "b" }], counts: {} }, bounds);
    expect(route.counts.clipped).toEqual({ "320": 2 });
  });
  it("ignores nonsense counts", () => {
    const route = newRouteResult(identity("a.html"));
    recordProbe(route, 320, { findings: [], counts: { clipped: Number.NaN, uncontained: -4, "page-overflow": 2.9 } }, bounds);
    expect(route.counts).toEqual({ "page-overflow": { "320": 2 } });
  });
  it("sanitizes details: scalars only, bounded strings, no kind key", () => {
    const detail = sanitizeDetail({ kind: "x", s: "y".repeat(1000), n: 3, nan: Number.NaN, b: true, o: { a: 1 }, u: undefined });
    expect(Object.keys(detail).sort()).toEqual(["b", "n", "s"]);
    expect((detail.s as string).length).toBeLessThan(300);
  });
  it("finalizes a route as audited only when every width ran", () => {
    expect(audited("a.html").status).toBe("audited");
    const partial = newRouteResult(identity("b.html"));
    recordProbe(partial, 320, { findings: [], counts: {} }, bounds);
    expect(finalizeRoute(partial, AUDIT_WIDTHS).status).toBe("not-audited");
    expect(partial.note).toMatch(/required context\/viewport/);
    const portraitOnly = newRouteResult(identity("portrait.html"));
    for (const viewport of AUDIT_CONTEXTS[0]!.viewports) recordProbe(portraitOnly, viewport.width, { findings: [], counts: {} }, bounds, "light-portrait", viewport.height);
    expect(finalizeRoute(portraitOnly, AUDIT_WIDTHS).status).toBe("not-audited");
  });
  it("rejects missing, duplicate and extra context cells", () => {
    const complete = (path: string): RouteResult => {
      const route = newRouteResult(identity(path));
      for (const context of AUDIT_CONTEXTS) {
        for (const viewport of context.viewports) recordProbe(route, viewport.width, { findings: [], counts: {} }, bounds, context.id, viewport.height);
      }
      return finalizeRoute(route, AUDIT_WIDTHS, AUDIT_CONTEXTS);
    };
    const missing = complete("missing.html");
    missing.coverage["dark-portrait"]!.pop();
    expect(finalizeRoute(missing, AUDIT_WIDTHS, AUDIT_CONTEXTS).status).toBe("not-audited");

    const duplicate = complete("duplicate.html");
    duplicate.coverage["dark-portrait"]!.push(duplicate.coverage["dark-portrait"]![0]!);
    expect(finalizeRoute(duplicate, AUDIT_WIDTHS, AUDIT_CONTEXTS).status).toBe("not-audited");
    expect(duplicate.coverageIssues.some((issue) => issue.includes("duplicate evidence"))).toBe(true);

    const extra = complete("extra.html");
    extra.coverage["unknown-state"] = ["320x800"];
    expect(finalizeRoute(extra, AUDIT_WIDTHS, AUDIT_CONTEXTS).status).toBe("not-audited");
    expect(extra.coverageIssues).toContain("unexpected context unknown-state");
  });
  it("validates state ids, viewport uniqueness and orientation labels", () => {
    const valid = contextMatrixProblems(AUDIT_CONTEXTS);
    expect(valid).toEqual([]);
    const duplicate = { ...AUDIT_CONTEXTS[0]!, viewports: [AUDIT_CONTEXTS[0]!.viewports[0]!, AUDIT_CONTEXTS[0]!.viewports[0]!] };
    expect(contextMatrixProblems([duplicate])).toContain("context light-portrait repeats viewport 320x800");
    const mislabeled = { ...AUDIT_CONTEXTS[0]!, viewports: [{ width: 1280, height: 800 }] };
    expect(contextMatrixProblems([mislabeled])).toContain("context light-portrait labels 1280x800 with the wrong orientation");
    expect(contextMatrixProblems([AUDIT_CONTEXTS[0]!, AUDIT_CONTEXTS[0]!])).toContain("duplicate context id light-portrait");
  });
  it("keeps a note set earlier and records load errors as blocking evidence", () => {
    const route = newRouteResult(identity("a.html"));
    route.note = "run-time bound";
    expect(finalizeRoute(route, AUDIT_WIDTHS).note).toBe("run-time bound");
    const failed = newRouteResult(identity("b.html"));
    recordLoadError(failed, 320, "navigation timeout", bounds);
    expect(finalizeRoute(failed, AUDIT_WIDTHS).status).toBe("load-error");
    expect(failed.counts["load-error"]).toEqual({ "320": 1 });
  });
});

describe("verdict", () => {
  it("PASS: everything audited, reconciled, nothing found", () => {
    expect(verdictOf([audited("a.html")])).toMatchObject({ verdict: "PASS", reasons: [] });
  });
  it("baseline-only route evidence cannot pass the default four-context report", () => {
    const report = buildReport({ browser: { product: "Chrome", version: "158.0" }, widths: AUDIT_WIDTHS, bounds: DEFAULT_BOUNDS, policy: FINDING_POLICY, mounts: [mount], routes: [baselineOnly("baseline.html")], reconciliations: [okRecon], rejected: [], unexpectedRequests: [], elapsedMs: 0 });
    expect(report.verdict).toBe("INCOMPLETE");
    expect(report.statesRun).toEqual(["javascript-disabled", "context:light-portrait"]);
    expect(report.statesNotRun.map((state) => state.state)).toEqual(expect.arrayContaining(["context:dark-portrait", "context:light-landscape", "context:dark-landscape"]));
    expect(report.routes[0]!.status).toBe("not-audited");
  });
  it("FAIL on a blocking finding", () => {
    const route = audited("a.html");
    recordFinding(route, "clipped", 320, {}, bounds);
    const result = verdictOf([route]);
    expect(result.verdict).toBe("FAIL");
    expect(result.blockingFindings).toBe(1);
    expect(result.reasons[0]).toMatch(/clipped/);
  });
  it("a relaxed kind is reported but does not fail", () => {
    const route = audited("a.html");
    recordFinding(route, "small-text", 320, {}, bounds);
    const policy = { ...FINDING_POLICY, "small-text": { blocking: false, reason: "tracked in #1" } };
    const result = verdictOf([route], { policy });
    expect(result).toMatchObject({ verdict: "PASS", blockingFindings: 0, reportedOnlyFindings: 1 });
    expect(result.reasons[0]).toMatch(/reported-only/);
  });
  it("INCOMPLETE for an invalid (reasonless) relaxation, never PASS", () => {
    const policy = { ...FINDING_POLICY, "small-text": { blocking: false } };
    expect(verdictOf([audited("a.html")], { policy }).verdict).toBe("INCOMPLETE");
  });
  it("INCOMPLETE when a manifest route was not audited", () => {
    const missing = { ...okRecon, manifest: "mismatch" as const, missingFromAudit: ["gone.html"], ok: false };
    const result = verdictOf([audited("a.html")], { reconciliations: [missing] });
    expect(result.verdict).toBe("INCOMPLETE");
    expect(result.reasons.join()).toMatch(/in the manifest but not audited/);
  });
  it("INCOMPLETE for unexpected routes, changed bytes, and an absent manifest", () => {
    const base = { ...okRecon, ok: false };
    expect(verdictOf([audited("a.html")], { reconciliations: [{ ...base, notInManifest: ["x.html"] }] }).reasons.join()).toMatch(/not in the manifest/);
    expect(verdictOf([audited("a.html")], { reconciliations: [{ ...base, hashMismatch: ["x.html"] }] }).reasons.join()).toMatch(/differ from the manifest/);
    const absent = verdictOf([audited("a.html")], { reconciliations: [{ ...base, manifest: "absent" }] });
    expect(absent.verdict).toBe("INCOMPLETE");
    expect(absent.reasons.join()).toMatch(/no deploy manifest/);
  });
  it("an explicitly allowed absent manifest passes, with the caveat stated", () => {
    const allowed = verdictOf([audited("a.html")], { reconciliations: [{ ...okRecon, manifest: "absent-allowed" }] });
    expect(allowed.verdict).toBe("PASS");
    expect(allowed.reasons.join()).toMatch(/not reconciled/);
  });
  it("INCOMPLETE for no routes, unknown browser, an unaudited route or an uninventoried file", () => {
    expect(verdictOf([]).verdict).toBe("INCOMPLETE");
    expect(verdictOf([audited("a.html")], { browserVersion: undefined }).verdict).toBe("INCOMPLETE");
    expect(verdictOf([audited("a.html")], { browserVersion: "" }).verdict).toBe("INCOMPLETE");
    expect(verdictOf([audited("a.html"), newRouteResult(identity("b.html"))]).verdict).toBe("INCOMPLETE");
    expect(verdictOf([audited("a.html")], { rejected: [{ relativePath: "x.html", reason: "big" }] }).verdict).toBe("INCOMPLETE");
  });
  it("FAIL is not masked by missing evidence, and lists both", () => {
    const route = audited("a.html");
    recordFinding(route, "page-overflow", 320, {}, bounds);
    const result = verdictOf([route, newRouteResult(identity("b.html"))]);
    expect(result.verdict).toBe("FAIL");
    expect(result.reasons.join()).toMatch(/missing required responsive evidence/);
  });
  it("a load error fails", () => {
    const route = newRouteResult(identity("a.html"));
    recordLoadError(route, 320, "boom", bounds);
    expect(verdictOf([finalizeRoute(route, AUDIT_WIDTHS)]).verdict).toBe("FAIL");
  });
});

describe("summary and report", () => {
  function sampleRoutes(): RouteResult[] {
    const a = audited("b.html");
    recordFinding(a, "clipped", 320, { selector: "x" }, bounds);
    recordFinding(a, "clipped", 360, { selector: "x" }, bounds);
    const b = audited("a.html");
    recordFinding(b, "clipped", 320, { selector: "y" }, bounds);
    return [a, b];
  }
  it("summarizes counts by kind and width", () => {
    expect(summarize(sampleRoutes(), FINDING_POLICY)).toEqual({ clipped: { total: 3, byWidth: { "320": 2, "360": 1 }, byEvidence: { "light-portrait@320x800": 2, "light-portrait@360x800": 1 }, routes: 2, blocking: true } });
  });
  it("assembles a report that states what did not run", () => {
    const report = buildReport({
      browser: { product: "Chrome", version: "158.0.0.0" },
      widths: AUDIT_WIDTHS,
      bounds: DEFAULT_BOUNDS,
      policy: FINDING_POLICY,
      mounts: [mount],
      routes: sampleRoutes(),
      reconciliations: [okRecon],
      rejected: [],
      unexpectedRequests: [],
      elapsedMs: 5,
    });
    expect(report.schema).toBe("pf02a-responsive-report/2");
    expect(report.verdict).toBe("FAIL");
    expect(report.routes.map((r) => r.relativePath)).toEqual(["a.html", "b.html"]);
    expect(report.summary.routesByStatus).toEqual({ audited: 2, "load-error": 0, "not-audited": 0 });
    expect(report.statesNotRun.slice(0, STATES_NOT_RUN.length)).toEqual(STATES_NOT_RUN);
    for (const required of ["zoom:200%-text", "reflow:400%@1280", "interaction:keyboard", "interaction:touch", "media:print"]) {
      expect(report.statesNotRun.map((s) => s.state)).toContain(required);
    }
    expect(report.statesNotRun.every((s) => s.status === "NOT_RUN")).toBe(true);
    expect(report.statesRun).toContain("javascript-disabled");
    expect(report.statesRun).toEqual(expect.arrayContaining(["context:dark-portrait", "context:light-landscape", "context:dark-landscape"]));
    expect(report.contexts).toEqual(AUDIT_CONTEXTS);
    expect(report.browser).toEqual({ product: "Chrome", version: "158.0.0.0" });
  });
  it("records a missing browser as null (and the verdict cannot be PASS)", () => {
    const report = buildReport({ browser: undefined, widths: AUDIT_WIDTHS, bounds: DEFAULT_BOUNDS, policy: FINDING_POLICY, mounts: [mount], routes: [audited("a.html")], reconciliations: [okRecon], rejected: [], unexpectedRequests: [], elapsedMs: 0 });
    expect(report.browser).toBeNull();
    expect(report.verdict).toBe("INCOMPLETE");
    expect(report.statesRun).toEqual([]);
    expect(report.statesNotRun.map((state) => state.state)).toEqual(expect.arrayContaining(AUDIT_CONTEXTS.map((context) => `context:${context.id}`)));
  });
  it("enforces the report size bound by dropping details from the last routes first, keeping counts", () => {
    const routes = Array.from({ length: 6 }, (_, i) => {
      const route = audited(`p${i}.html`);
      for (let n = 0; n < 2; n += 1) recordFinding(route, "uncontained", 320, { selector: "x".repeat(200) }, bounds);
      return route;
    });
    const make = () => buildReport({ browser: { product: "C", version: "1" }, widths: AUDIT_WIDTHS, bounds: DEFAULT_BOUNDS, policy: FINDING_POLICY, mounts: [mount], routes: routes.map((r) => structuredClone(r)), reconciliations: [okRecon], rejected: [], unexpectedRequests: [], elapsedMs: 0 });
    const full = make();
    const size = reportBytes(full);
    expect(enforceReportBudget(full, size)).toBe(full);
    expect(full.truncated).toBe(false);
    const tight = make();
    const result = enforceReportBudget(tight, size - 600);
    expect(result.truncated).toBe(true);
    expect(result.routes[0]!.findings).toHaveLength(2);
    expect(result.routes.at(-1)!.findings).toEqual([]);
    expect(result.routes.at(-1)!.droppedDetails).toBe(2);
    expect(result.routes.at(-1)!.counts.uncontained).toEqual({ "320": 2 });
    expect(result.verdict).toBe("FAIL");
    expect(reportBytes(result)).toBeLessThanOrEqual(size - 600);
  });
  it("refuses to emit a report that cannot fit even without details", () => {
    const report = buildReport({ browser: { product: "C", version: "1" }, widths: AUDIT_WIDTHS, bounds: DEFAULT_BOUNDS, policy: FINDING_POLICY, mounts: [mount], routes: [audited("a.html")], reconciliations: [okRecon], rejected: [], unexpectedRequests: [], elapsedMs: 0 });
    expect(() => enforceReportBudget(report, 100)).toThrow(/exceeds/);
  });
  it("lists the documented widths narrowest first", () => {
    expect([...AUDIT_WIDTHS]).toEqual([320, 360, 390, 768, 1280]);
    expect([...AUDIT_WIDTHS]).toEqual([...AUDIT_WIDTHS].sort((a, b) => a - b));
    const kinds: FindingKind[] = [...FINDING_KINDS];
    expect(kinds).toHaveLength(11);
  });
});
