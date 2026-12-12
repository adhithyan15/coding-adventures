/**
 * Tests for the effectful boundary using fakes: the run loop (inventory,
 * reconciliation, resolver, bounds, concurrency, failure handling), the command
 * line, and the real filesystem host against a temporary directory.  No browser.
 */
import { mkdir, mkdtemp, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, posix } from "node:path";
import { describe, expect, it } from "vitest";
import { sha256Base64 } from "./responsive-audit-core.js";
import {
  AUDIT_ORIGIN,
  createNodeHost,
  exitCodeFor,
  formatSummary,
  parseArgs,
  resolveMountId,
  runAudit,
  type AuditHost,
  type BrowserDriver,
  type RouteProbeOutcome,
  type RouteProbeRequest,
} from "./responsive-audit.js";

const enc = (text: string): Uint8Array => new TextEncoder().encode(text);

/** An in-memory host: `files` maps `<dir>/<relative>` to contents. */
function fakeHost(files: Record<string, string>, clock = { t: 0, step: 0 }): AuditHost & { written: Map<string, string> } {
  const written = new Map<string, string>();
  return {
    written,
    async listFiles(dir) {
      return Object.keys(files).filter((key) => key.startsWith(`${dir}/`)).map((key) => key.slice(dir.length + 1)).sort();
    },
    async readFile(dir, relative) {
      const text = files[`${dir}/${relative}`];
      return text === undefined ? null : enc(text);
    },
    async readOptionalText(path) {
      return files[path] ?? null;
    },
    // In-memory paths are POSIX-shaped on every OS, so the fake answers with
    // posix rules; this is what proves the core never applies native path rules.
    defaultManifestPath(dir) {
      return posix.join(posix.dirname(dir), ".forme", "deploy-input", "deploy-manifest.json");
    },
    async writeReport(path, text) {
      written.set(path, text);
    },
    now: () => {
      clock.t += clock.step;
      return clock.t;
    },
  };
}

type Behaviour = (request: RouteProbeRequest, route: string) => RouteProbeOutcome | Promise<RouteProbeOutcome>;

function fakeDriver(behaviour: Behaviour, version = "158.0.0.0"): BrowserDriver & { workers: number; closed: number; requests: string[] } {
  const driver = {
    workers: 0,
    closed: 0,
    requests: [] as string[],
    async version() {
      return { product: "FakeChrome", version };
    },
    async openWorker() {
      driver.workers += 1;
      return {
        async probeRoute(request: RouteProbeRequest) {
          driver.requests.push(request.url);
          return behaviour(request, request.url);
        },
        async close() {
          driver.closed += 1;
        },
      };
    },
    async close() {},
  };
  return driver;
}

const clean = (request: RouteProbeRequest): RouteProbeOutcome => ({
  perViewport: request.contexts.flatMap((context) => context.viewports.map(({ width, height }) => ({ context: context.id, width, height, result: { findings: [], counts: {} } }))),
  rejectedRequests: [],
});

describe("runAudit", () => {
  const files = { "/d/index.html": "<h1>home", "/d/a/index.html": "<h1>a", "/d/style.css": "p{}", "/d/note.txt": "x" };

  it("audits every html route at every width, narrowest first, and passes when clean", async () => {
    const driver = fakeDriver(clean);
    const report = await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true }, fakeHost(files), driver);
    expect(report.verdict).toBe("PASS");
    expect(report.summary.routes).toBe(2);
    expect(driver.requests.sort()).toEqual([`${AUDIT_ORIGIN}/coding-adventures/`, `${AUDIT_ORIGIN}/coding-adventures/a/`]);
    expect(report.routes.every((r) => r.widthsAudited.join() === "320,360,390,768,1280")).toBe(true);
    expect(report.routes.every((r) => Object.keys(r.coverage).length === 4)).toBe(true);
    expect(report.routes.every((r) => r.coverage["dark-landscape"]?.length === 5)).toBe(true);
    expect(report.reconciliation[0]!.manifest).toBe("absent-allowed");
    expect(report.browser).toEqual({ product: "FakeChrome", version: "158.0.0.0" });
  });

  it("asks for document-level checks at the first width only", async () => {
    let seen: boolean[] = [];
    await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true }, fakeHost({ "/d/index.html": "x" }), fakeDriver((request) => {
      seen = request.widths.map((w, i) => request.probeOptionsFor(w, i === 0).documentChecks);
      return clean(request);
    }));
    expect(seen).toEqual([true, false, false, false, false]);
  });

  it("is INCOMPLETE without a manifest unless explicitly allowed", async () => {
    const report = await runAudit({ mounts: [{ dir: "/d", dest: "" }] }, fakeHost(files), fakeDriver(clean));
    expect(report.verdict).toBe("INCOMPLETE");
    expect(report.reconciliation[0]!.manifest).toBe("absent");
  });

  it("reconciles against a manifest next to the dist directory and passes", async () => {
    const withManifest = { ...files, "/.forme/deploy-input/deploy-manifest.json": JSON.stringify({ files: { "index.html": { sha256: sha256Base64(enc("<h1>home")) }, "a/index.html": { sha256: sha256Base64(enc("<h1>a")) }, "style.css": {} } }) };
    const report = await runAudit({ mounts: [{ dir: "/d", dest: "" }] }, fakeHost(withManifest), fakeDriver(clean));
    expect(report.reconciliation[0]).toMatchObject({ manifest: "reconciled", ok: true, manifestHtmlCount: 2 });
    expect(report.verdict).toBe("PASS");
  });

  it("is INCOMPLETE when the manifest lists a page that is not in the artifact", async () => {
    const manifest = JSON.stringify({ files: { "index.html": {}, "a/index.html": {}, "gone.html": {} } });
    const report = await runAudit({ mounts: [{ dir: "/d", dest: "", manifest: "/m.json" }] }, fakeHost({ ...files, "/m.json": manifest }), fakeDriver(clean));
    expect(report.verdict).toBe("INCOMPLETE");
    expect(report.reconciliation[0]!.missingFromAudit).toEqual(["gone.html"]);
  });

  it("fails loudly when an explicit manifest does not exist", async () => {
    await expect(runAudit({ mounts: [{ dir: "/d", dest: "", manifest: "/nope.json" }] }, fakeHost(files), fakeDriver(clean))).rejects.toThrow(/manifest not found/);
  });

  it("rejects an unreadable manifest rather than reconciling to nothing", async () => {
    await expect(runAudit({ mounts: [{ dir: "/d", dest: "", manifest: "/m.json" }] }, fakeHost({ ...files, "/m.json": "{" }), fakeDriver(clean))).rejects.toThrow(/not valid JSON/);
  });

  it("serves only audited bytes: html from memory, assets from the mount, everything else rejected", async () => {
    const results: Record<string, string> = {};
    const driver = fakeDriver(async (request) => {
      for (const [name, url] of Object.entries({
        page: `${AUDIT_ORIGIN}/coding-adventures/a/`,
        css: `${AUDIT_ORIGIN}/coding-adventures/style.css?v=1`,
        missing: `${AUDIT_ORIGIN}/coding-adventures/nope.css`,
        foreign: "https://example.com/x.js",
        junk: "not a url",
        traversal: `${AUDIT_ORIGIN}/coding-adventures/../etc/passwd`,
      })) {
        const resolution = await request.resolve(url);
        results[name] = resolution.kind === "serve" ? `${resolution.contentType}|${new TextDecoder().decode(resolution.body)}` : `reject:${resolution.reason}`;
      }
      return clean(request);
    });
    await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true, bounds: { concurrency: 1, maxRoutes: 1 } }, fakeHost(files), driver);
    expect(results).toEqual({
      page: "text/html; charset=utf-8|<h1>a",
      css: "text/css; charset=utf-8|p{}",
      missing: "reject:no audited file at this path",
      foreign: "reject:foreign origin",
      junk: "reject:unparsable URL",
      traversal: "reject:no audited file at this path",
    });
  });

  it("treats host paths as opaque: a Windows-shaped mount inventories the same on every OS", async () => {
    // Regression: the core used to resolve() mount directories with the native
    // path rules, so on Windows "/d" became "D:\\d" and an in-memory host found
    // nothing (every route INCOMPLETE).  Only the host may interpret its paths.
    const dir = "C:\\site\\dist";
    const host = fakeHost({ [`${dir}/index.html`]: "<h1>x" });
    const report = await runAudit({ mounts: [{ dir, dest: "" }], allowMissingManifest: true }, host, fakeDriver(clean));
    expect(report.routes.map((r) => r.url)).toEqual(["/coding-adventures/"]);
    expect(report.mounts[0]!.dir).toBe(dir);
  });

  it("serves the bytes it hashed, even if the file changes afterwards", async () => {
    const host = fakeHost({ "/d/index.html": "first" });
    let served = "";
    const report = await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true }, host, fakeDriver(async (request) => {
      const resolution = await request.resolve(request.url);
      served = resolution.kind === "serve" ? new TextDecoder().decode(resolution.body) : "";
      return clean(request);
    }));
    expect(served).toBe("first");
    expect(report.routes[0]!.sizeBytes).toBe(5);
  });

  it("records rejected requests as unexpected-request findings (blocking)", async () => {
    const report = await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true }, fakeHost({ "/d/index.html": "x" }), fakeDriver((request) => ({ ...clean(request), rejectedRequests: ["https://tracker.example/p.gif"] })));
    expect(report.verdict).toBe("FAIL");
    expect(report.summary.byKind["unexpected-request"]!.total).toBe(1);
    expect(report.unexpectedRequests).toEqual(["https://tracker.example/p.gif"]);
  });

  it("turns a navigation failure into a blocking load-error and replaces the worker", async () => {
    const driver = fakeDriver((request) => ({ perViewport: [], rejectedRequests: [], error: `navigation timeout for ${request.url}` }));
    const report = await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true, bounds: { concurrency: 1 } }, fakeHost(files), driver);
    expect(report.verdict).toBe("FAIL");
    expect(report.summary.routesByStatus["load-error"]).toBe(2);
    expect(report.statesRun).toEqual([]);
    expect(report.statesNotRun.map((state) => state.state)).toEqual(expect.arrayContaining(["context:light-portrait", "context:dark-portrait", "context:light-landscape", "context:dark-landscape"]));
    expect(driver.workers).toBe(3); // one initial + one replacement per failed route
    expect(driver.closed).toBe(3);
  });

  it("records the width at which a mid-run failure happened", async () => {
    const report = await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true }, fakeHost({ "/d/index.html": "x" }), fakeDriver((request) => ({
      perViewport: request.contexts[0]!.viewports.slice(0, 2).map(({ width, height }) => ({ context: request.contexts[0]!.id, width, height, result: { findings: [], counts: {} } })),
      rejectedRequests: [],
      error: "probe timed out",
    })));
    expect(report.routes[0]!.findings[0]).toMatchObject({ kind: "load-error", context: "unknown" });
    expect(report.routes[0]!.widthsAudited).toEqual([320, 360]);
    expect(report.statesRun).toEqual(["javascript-disabled", "context:light-portrait"]);
    expect(report.statesNotRun.map((state) => state.state)).toEqual(expect.arrayContaining(["context:dark-portrait", "context:light-landscape", "context:dark-landscape"]));
  });

  it("refuses omitted, duplicate, and mismatched context evidence", async () => {
    const report = await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true }, fakeHost({ "/d/index.html": "x" }), fakeDriver((request) => {
      const expected = clean(request).perViewport;
      return { perViewport: [...expected.slice(1), expected[1]!, { ...expected[0]!, context: "mystery-state" }], rejectedRequests: [] };
    }));
    expect(report.verdict).toBe("INCOMPLETE");
    expect(report.routes[0]!.status).toBe("not-audited");
    expect(report.routes[0]!.coverageIssues).toEqual(expect.arrayContaining([expect.stringMatching(/duplicate evidence/)]));
    expect(report.routes[0]!.coverageIssues).toEqual(expect.arrayContaining([expect.stringMatching(/unexpected evidence/)]));
  });

  it("does not audit beyond the route cap, and says so (INCOMPLETE)", async () => {
    const driver = fakeDriver(clean);
    const report = await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true, bounds: { maxRoutes: 1, concurrency: 1 } }, fakeHost(files), driver);
    expect(driver.requests).toHaveLength(1);
    expect(report.verdict).toBe("INCOMPLETE");
    expect(report.routes.filter((r) => r.status === "not-audited")[0]!.note).toMatch(/route cap/);
  });

  it("stops at the run-time bound and says so (INCOMPLETE)", async () => {
    const clock = { t: 0, step: 1000 };
    const driver = fakeDriver(clean);
    const report = await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true, bounds: { maxTotalMs: 2500, concurrency: 1 } }, fakeHost({ "/d/a.html": "a", "/d/b.html": "b", "/d/c.html": "c", "/d/d.html": "d" }, clock), driver);
    expect(report.verdict).toBe("INCOMPLETE");
    expect(report.summary.routesByStatus["not-audited"]).toBeGreaterThan(0);
    expect(report.routes.find((r) => r.status === "not-audited")!.note).toMatch(/run-time bound/);
  });

  it("runs at most the configured number of workers", async () => {
    const driver = fakeDriver(clean);
    await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true, bounds: { concurrency: 2 } }, fakeHost({ "/d/a.html": "a", "/d/b.html": "b", "/d/c.html": "c" }), driver);
    expect(driver.workers).toBe(2);
  });

  it("is INCOMPLETE for an empty artifact, and for an unknown browser", async () => {
    expect((await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true }, fakeHost({}), fakeDriver(clean))).verdict).toBe("INCOMPLETE");
    expect((await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true }, fakeHost(files), fakeDriver(clean, ""))).verdict).toBe("INCOMPLETE");
  });

  it("rejects oversized html files visibly", async () => {
    const report = await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true, bounds: { maxHtmlBytes: 3 } }, fakeHost({ "/d/big.html": "123456" }), fakeDriver(clean));
    expect(report.rejected).toHaveLength(1);
    expect(report.verdict).toBe("INCOMPLETE");
  });

  it("supports several mounts and refuses overlapping URLs", async () => {
    const multi = { "/a/index.html": "A", "/b/index.html": "B" };
    const report = await runAudit({ mounts: [{ dir: "/a", dest: "" }, { dir: "/b", dest: "other" }], allowMissingManifest: true }, fakeHost(multi), fakeDriver(clean));
    expect(report.routes.map((r) => r.url)).toEqual(["/coding-adventures/", "/coding-adventures/other/"]);
    await expect(runAudit({ mounts: [{ dir: "/a", dest: "" }, { dir: "/b", dest: "" }], allowMissingManifest: true }, fakeHost(multi), fakeDriver(clean))).rejects.toThrow(/claimed by both/);
  });

  it("derives unique mount ids", () => {
    expect(resolveMountId("", new Set())).toBe("root");
    expect(resolveMountId("", new Set(["root"]))).toBe("root-2");
    expect(resolveMountId("products/", new Set())).toBe("products");
  });
});

describe("command line", () => {
  it("parses mounts, manifests and bounds", () => {
    const options = parseArgs(["--out", "r.json", "--concurrency", "2", "--max-routes", "9", "--max-ms", "1000", "--allow-missing-manifest", "--manifest", "products=m.json", "=dist", "products=../p/dist", "--"]);
    expect(options).toEqual({
      out: "r.json",
      allowMissingManifest: true,
      bounds: { concurrency: 2, maxRoutes: 9, maxTotalMs: 1000 },
      mounts: [{ dir: "dist", dest: "" }, { dir: "../p/dist", dest: "products", manifest: "m.json" }],
    });
  });
  it("treats a bare directory as the site root and defaults the report path", () => {
    expect(parseArgs(["dist"])).toMatchObject({ mounts: [{ dir: "dist", dest: "" }], out: "dist/.forme-responsive-report.json", allowMissingManifest: false });
  });
  it.each([
    [[], /at least one/],
    [["--bogus", "d"], /unknown option/],
    [["--concurrency", "x", "d"], /positive integer/],
    [["--max-ms", "0", "d"], /positive integer/],
    [["--manifest", "nope", "d"], /<dest>=<path>/],
    [["--manifest", "zzz=m.json", "d"], /unknown mount/],
    [["--out", "", "d"], /--out needs/],
    [["p="], /no directory/],
  ] as [string[], RegExp][])("rejects bad arguments %j", (argv, message) => {
    expect(() => parseArgs(argv)).toThrow(message);
  });
  it("maps verdicts to exit codes", () => {
    expect([exitCodeFor("PASS"), exitCodeFor("FAIL"), exitCodeFor("INCOMPLETE")]).toEqual([0, 1, 2]);
  });
  it("prints a summary naming the verdict, reasons, kinds and un-run states", async () => {
    const report = await runAudit({ mounts: [{ dir: "/d", dest: "" }], allowMissingManifest: true }, fakeHost({ "/d/index.html": "x" }), fakeDriver((request) => ({ ...clean(request), rejectedRequests: ["https://x.example/"] })));
    const text = formatSummary(report);
    expect(text).toMatch(/^PF02a responsive audit: FAIL/);
    expect(text).toMatch(/blocking unexpected-request: 1 on 1 route/);
    expect(text).toMatch(/states not run: zoom:200%-text/);
  });
});

describe("node host", () => {
  it("lists regular files, refuses symlinks and traversal, reports missing optional files", async () => {
    const root = await mkdtemp(join(tmpdir(), "pf02a-"));
    try {
      const dist = join(root, "dist");
      await mkdir(join(dist, "sub"), { recursive: true });
      await writeFile(join(dist, "index.html"), "<p>x");
      await writeFile(join(dist, "sub", "a b.css"), "p{}");
      await writeFile(join(root, "secret.txt"), "secret");
      await symlink(join(root, "secret.txt"), join(dist, "link.txt"));
      const host = createNodeHost();
      expect(await host.listFiles(dist)).toEqual(["index.html", "sub/a b.css"]);
      expect(new TextDecoder().decode((await host.readFile(dist, "sub/a b.css", 100))!)).toBe("p{}");
      expect(await host.readFile(dist, "link.txt", 100)).toBeNull();
      expect(await host.readFile(dist, "../secret.txt", 100)).toBeNull();
      expect(await host.readFile(dist, "missing.css", 100)).toBeNull();
      expect(await host.readFile(dist, "index.html", 2)).toBeNull();
      expect(await host.readOptionalText(join(root, "nope.json"))).toBeNull();
      expect(await host.readOptionalText(join(root, "secret.txt"))).toBe("secret");
      await expect(host.readOptionalText(root)).rejects.toThrow();
      await host.writeReport(join(root, "out", "r.json"), "{}");
      expect(await host.readOptionalText(join(root, "out", "r.json"))).toBe("{}");
      expect(host.defaultManifestPath(dist)).toBe(join(root, ".forme", "deploy-input", "deploy-manifest.json"));
      expect(host.now()).toBeGreaterThan(0);
    } finally {
      await rm(root, { recursive: true });
    }
  });
});
