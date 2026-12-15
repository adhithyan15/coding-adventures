import { readFile, readdir } from "node:fs/promises";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { createHash } from "node:crypto";
import { buildReport, describeOutput, reportJson } from "./build-report.ts";
import { existsAtHead, lintProduct, loadWordlist } from "./claims.ts";
import { LINES, MEASURED_AT, STATUSES, STATUS_MEANINGS, lineId, parseProductModel, type ProductModel } from "./model.ts";
import { BASE, SITE_ORIGIN, STATUS_GLYPHS, document } from "./site-shell.ts";
import { renderCatalog, renderProductPage } from "./render-products.ts";
import { fileURLToPath } from "node:url";

const dataDir = new URL("./data/", import.meta.url);
const repoRoot = resolve(fileURLToPath(new URL(".", import.meta.url)), "../../..");
const files = (await readdir(dataDir)).filter(name => name.endsWith(".product")).sort();
const raws = await Promise.all(files.map(async name => JSON.parse(await readFile(new URL(name, dataDir), "utf8"))));
const models = raws.map((raw, i) => parseProductModel(raw, files[i]));
const kiln = models.find(model => model.slug === "kiln")!;
/** Stand-ins for the placeholders Forme's resolve-assets stage would attach. */
const fakeAssets = (model: ProductModel) => new Map(model.screenshots.map((shot, i) => [shot.src, `forme-asset:test-${i}`]));
const raw = (slug: string) => structuredClone(raws[files.indexOf(`${slug}.product`)]);

describe("product model", () => {
  it("bounds showcase content and rejects unknown fields, empty copy and stat tokens", () => {
    const good = raw("forme");
    expect(parseProductModel(good).showcase?.benefits.length).toBe(4);
    for (const mutate of [
      (x: typeof good) => { x.showcase.extra = "typo"; },
      (x: typeof good) => { x.showcase.headline = " "; },
      (x: typeof good) => { x.showcase.summary = "{{stat:counts.packages}}"; },
      (x: typeof good) => { x.showcase.benefits = []; },
      (x: typeof good) => { x.showcase.workflow = Array(7).fill({ title: "x", body: "y" }); },
      (x: typeof good) => { x.showcase.benefits[0].html = "<b>unsafe</b>"; },
    ]) {
      const bad = structuredClone(good); mutate(bad);
      expect(() => parseProductModel(bad)).toThrow();
    }
  });
  it("accepts every product file, seeds included, with the slug equal to the file stem", () => {
    expect(models.map(model => model.slug)).toEqual(files.map(name => name.replace(/\.product$/, "")));
    expect(models.map(model => model.slug)).toEqual(expect.arrayContaining(["build-tool", "kiln", "lattice"]));
  });

  it("rejects words outside the closed vocabulary", () => {
    expect(() => parseProductModel({ ...raw("kiln"), status: "Shipped" })).toThrow(/status must be one of/);
    const bad = raw("kiln"); bad.evidence[0].badge = "Verified";
    expect(() => parseProductModel(bad)).toThrow(/badge must be one of/);
    expect(() => parseProductModel({ ...raw("kiln"), line: "misc" })).toThrow(/line must be one of/);
  });

  it("requires limitations below Live", () => {
    expect(() => parseProductModel({ ...raw("kiln"), limitations: [] })).toThrow(/non-empty for status Prototype/);
    expect(() => parseProductModel({ ...raw("lattice"), limitations: [] })).not.toThrow();
    const stamp = { sha: "338e8379456", date: "2026-12-14" };
    expect(parseProductModel({ ...raw("lattice"), measuredAt: stamp }).measuredAt).toEqual(stamp);
    expect(() => parseProductModel({ ...raw("lattice"), measuredAt: { ...stamp, by: "me" } })).toThrow(/measuredAt has unknown key|measuredAt/);
    expect(() => parseProductModel({ ...raw("lattice"), measuredAt: { sha: "338E837", date: stamp.date } })).toThrow(/sha must be 7 to 40 lowercase hex/);
    expect(() => parseProductModel({ ...raw("lattice"), measuredAt: { sha: stamp.sha, date: "14/12/2026" } })).toThrow(/date must be YYYY-MM-DD/);
    expect(() => parseProductModel({ ...raw("lattice"), measuredAt: { sha: stamp.sha, date: "2026-11-29" } })).toThrow(/earlier than the seed snapshot/);
  });

  it("rejects unsafe links, paths and unknown fields", () => {
    for (const href of ["javascript:alert(1)", "//evil.example/x", "http://example.com"]) {
      const bad = raw("lattice"); bad.demo.href = href;
      expect(() => parseProductModel(bad)).toThrow(/root-relative path or an https URL/);
    }
    for (const path of ["../etc/passwd", "/etc/passwd", "a/../b"]) {
      const bad = raw("lattice"); bad.paths = [path];
      expect(() => parseProductModel(bad)).toThrow(/repository-relative path/);
    }
    expect(() => parseProductModel({ ...raw("lattice"), extra: 1 })).toThrow(/unknown field/);
    expect(() => parseProductModel({ ...raw("lattice"), pitch: "{{stat:counts.packages}} bricks" })).toThrow(/stat tokens/);
  });
});

describe("claims lint", () => {
  it("includes showcase copy in the privacy checks", () => {
    const value = raw("forme");
    // Construct the synthetic path at runtime so source lint can scan this file normally.
    value.showcase.benefits[0].body = ["", "home", "private", "path"].join("/");
    expect(lintProduct(parseProductModel(value), { repoRoot })).toEqual(expect.arrayContaining([expect.stringContaining("absolute home path")]));
  });
  it("passes every seed product against the repository", () => {
    for (const model of models) expect(lintProduct(model, { repoRoot })).toEqual([]);
  });

  it("flags missing paths, unbacked Live claims and Kernel-checked", () => {
    const missing = { ...kiln, paths: ["code/does/not/exist/"] };
    expect(lintProduct(missing, { repoRoot }).join()).toMatch(/does not exist/);
    const live = { ...kiln, status: "Live" as const };
    expect(lintProduct(live, { repoRoot }).join()).toMatch(/status Live needs/);
    const kernel: ProductModel = { ...kiln, evidence: [{ ...kiln.evidence[0]!, badge: "Kernel-checked" }] };
    expect(lintProduct(kernel, { repoRoot }).join()).toMatch(/Kernel-checked/);
  });

  it("refuses home paths, emails and private-wordlist hits", () => {
    const dirty = { ...kiln, why: "see /Users/someone/x, mail a@b.example, the secret word" }; // privacy-lint: allow (deliberate fixture)
    const found = lintProduct(dirty, { repoRoot, wordlist: ["secret word"] }).join("\n");
    expect(found).toMatch(/home path/);
    expect(found).toMatch(/email/);
    expect(found).toMatch(/wordlist/);
  });

  it("fails closed when the wordlist file is unreadable", () => {
    expect(() => loadWordlist({ PORTFOLIO_PRIVACY_WORDLIST: "/nonexistent/wordlist" })).toThrow();
    expect(loadWordlist({})).toEqual([]);
  });
});

describe("renderer", () => {
  const css = "body{color:#000}";
  it("renders the benefits-first introduction as escaped, accessible static content", () => {
    const value = raw("forme"); value.showcase.headline = '<img src=x onerror="alert(1)">';
    const page = renderProductPage(parseProductModel(value), models, "");
    expect(page).toContain("&lt;img src=x onerror=");
    expect(page).not.toContain("<img");
    expect(page).not.toMatch(/<script\b/i);
    expect(page.match(/<h1>/g)).toHaveLength(1);
    expect(page).toContain('aria-labelledby="delivery-title"');
    expect(page).toContain('id="benefits"');
    expect(page).toContain('id="not-done"');
    expect(page).toContain('id="evidence"');
  });

  it("renders every section of the product template without JavaScript", () => {
    const page = renderProductPage(kiln, models, css);
    for (const id of ["why", "how", "try-it", "evidence", "not-done", "lego", "timeline", "source", "posts"]) {
      expect(page).toContain(`id="${id}-title"`);
    }
    expect(page).toContain(`As of <a href="https://github.com/adhithyan15/coding-adventures/commit/${kiln.measuredAt.sha}"><code>${kiln.measuredAt.sha}</code></a>`);
    expect(page.split('id="why"')[0].match(/Evidence: <\/span>Tested/g)).toHaveLength(1); // hero shows each badge once
    expect(page).toContain("Built with <a");
    expect(page).not.toContain("<script");
    expect(page.match(/<h1>/g)).toHaveLength(1);
  });

  it("omits the not-done section only for Live products", () => {
    const lattice = models.find(model => model.slug === "lattice")!;
    expect(renderProductPage(lattice, models, css)).not.toContain('id="not-done"');
    expect(renderProductPage(kiln, models, css)).toContain('id="not-done"');
  });

  it("escapes text", () => {
    const page = renderProductPage({ ...kiln, pitch: "<img src=x onerror=1>" }, models, css);
    expect(page).not.toContain("<img src=x");
  });

  it("groups the catalog by all seven product lines", () => {
    const page = renderCatalog(models, css);
    for (const line of LINES) expect(page).toContain(`id="line-${lineId(line.name)}"`);
    expect(page.match(/class="card"/g)).toHaveLength(models.length);
    expect(page).toContain('href="/coding-adventures/products/kiln/"');
    expect(page).not.toContain("No product page yet");
    // A product that has a page must never be listed as still in progress.
    const pending = [...page.matchAll(/Product pages in progress: ([^<]*)\./g)].flatMap(m => m[1].split(", "));
    for (const model of models) expect(pending).not.toContain(model.slug);
  });
});

describe("header navigation (PF02)", () => {
  const css = "body{color:#000}";
  const catalog = renderCatalog(models, css);
  const hrefsIn = (markup: string) => [...markup.matchAll(/<a [^>]*href="([^"]+)"/g)].map(match => match[1]);

  it("offers every link inline and in a CSS-only disclosure, so none is unreachable on a phone", () => {
    expect(catalog).toContain('<details class="nav-menu"><summary>Menu</summary><nav class="nav-panel"');
    const inline = catalog.match(/<nav class="nav-inline"[\s\S]*?<\/nav>/)![0];
    const panel = catalog.match(/<nav class="nav-panel"[\s\S]*?<\/nav>/)![0];
    expect(hrefsIn(panel)).toEqual(hrefsIn(inline));
    expect(hrefsIn(panel)).toHaveLength(5);
    expect(catalog).not.toMatch(/<script\b/);
  });

  it("marks the current section with aria-current=page in both navs", () => {
    const current = (html: string) => [...html.matchAll(/<a href="[^"]*" aria-current="page">([^<]+)<\/a>/g)].map(match => match[1]);
    expect(current(catalog)).toEqual(["Products", "Products"]);
    expect(current(renderProductPage(kiln, models, css))).toEqual(["Products", "Products"]);
    const factory = document({ title: "t", description: "d", canonical: `${SITE_ORIGIN}${BASE}/factory/playbook/`, css: "", body: "<main></main>" });
    expect(current(factory)).toEqual(["How it's built", "How it's built"]);
    const lookalike = document({ title: "t", description: "d", canonical: `${SITE_ORIGIN}${BASE}/productsx/`, css: "", body: "<main></main>" });
    expect(lookalike).not.toContain("aria-current");
  });

  it("keeps labels on one line and styles the current link beyond colour", async () => {
    const sheet = await readFile(new URL("./products.css", import.meta.url), "utf8");
    expect(sheet).toMatch(/\.site-header nav a \{[^}]*white-space: nowrap/);
    expect(sheet).toMatch(/\[aria-current="page"\][^}]*font-weight: 800[^}]*text-decoration: underline/);
    // The shell's own classes survive the per-page CSS slicer.
    const sliced = document({ title: "t", description: "d", canonical: "https://example.test/", css: sheet, body: "<main></main>" });
    for (const name of [".nav-menu summary", ".nav-panel", ".nav-inline"]) expect(sliced).toContain(name);
    // PF02a measures every element, including a closed disclosure's links, so
    // the closed panel must take no layout box at all.
    expect(sliced).toContain(".nav-menu:not([open]) .nav-panel{display:none}");
  });

  it("adds the favicon, theme colours and view transitions to every page", async () => {
    expect(catalog).toMatch(/<link rel="icon" href="data:image\/svg\+xml,%3Csvg[^"]*CA%3C\/text%3E%3C\/svg%3E/);
    expect(catalog).toContain('<meta name="theme-color" content="#fbfaf6" media="(prefers-color-scheme: light)">');
    expect(catalog).toContain('<meta name="theme-color" content="#101816" media="(prefers-color-scheme: dark)">');
    const sheet = await readFile(new URL("./products.css", import.meta.url), "utf8");
    const sliced = document({ title: "t", description: "d", canonical: "https://example.test/", css: sheet, body: "<main></main>" });
    expect(sliced).toContain("@media (prefers-reduced-motion:no-preference){@view-transition{navigation:auto}}");
  });
});

describe("status badges and key (WCAG 1.4.1)", () => {
  it("gives each status its own aria-hidden glyph, with the word kept as text", () => {
    const seen = new Set<string>();
    for (const status of STATUSES) {
      const model = models.find(item => item.status === status) ?? { ...kiln, status };
      const page = renderProductPage(model, models, "");
      const glyph = STATUS_GLYPHS[status];
      expect(page).toContain(`<li class="badge status status-${status.toLowerCase()}"><span class="status-glyph" aria-hidden="true">${glyph}</span><span class="sr-only">Status: </span>${status}</li>`);
      seen.add(glyph);
    }
    expect(seen.size).toBe(STATUSES.length);
  });

  it("tints the badge with a fill in the stylesheet", async () => {
    const sheet = await readFile(new URL("./products.css", import.meta.url), "utf8");
    expect(sheet).toMatch(/\.badge\.status-live[^{]*\.badge\.status-spec \{ background: color-mix\(in srgb, currentColor 12%, transparent\)/);
  });

  it("explains all five statuses in a key on the catalog", () => {
    const page = renderCatalog(models, "");
    expect(page).toContain('id="status-key"');
    const key = page.match(/<section class="status-key"[\s\S]*?<\/section>/)![0];
    for (const status of STATUSES) {
      expect(key).toContain(`status-${status.toLowerCase()}"><span class="status-glyph" aria-hidden="true">${STATUS_GLYPHS[status]}</span>${status}</span>`);
      expect(key).toContain(STATUS_MEANINGS[status]);
    }
  });
});

describe("at a glance strip", () => {
  const css = "";
  const page0 = (model: ProductModel) => renderProductPage(model, models, css, undefined, null, fakeAssets(model));
  const strip = (page: string) => page.match(/<section class="glance"[\s\S]*?<\/section>/)![0];

  it("sits directly under the hero, before the first section", () => {
    for (const model of models) {
      const page = page0(model);
      expect(page.match(/class="glance"/g)).toHaveLength(1);
      const at = page.indexOf('<section class="glance"');
      expect(page.lastIndexOf("</header>", at)).toBeGreaterThan(page.indexOf("<article>"));
      expect(page.slice(page.lastIndexOf("</header>", at), at).trim()).toBe("</header>");
      expect(at).toBeLessThan(page.indexOf('id="why"'));
    }
  });

  it("shows the status, a count per evidence kind, the known gaps and when it was measured", () => {
    const html = strip(page0(kiln));
    expect(html).toContain('class="status-glyph" aria-hidden="true"');
    expect(html).toContain(">Status</span>");
    const kinds = [...new Set(kiln.evidence.map(e => e.badge))];
    for (const kind of kinds) {
      const count = kiln.evidence.filter(e => e.badge === kind).length;
      expect(html).toContain(`<strong class="glance-value">${count}</strong><span class="glance-label">${kind}<span class="sr-only"> evidence ${count === 1 ? "item" : "items"}</span></span>`);
    }
    expect(html.match(/glance-label">[^<]*<span class="sr-only"> evidence/g)).toHaveLength(kinds.length);
    expect(html).toContain(`<strong class="glance-value">${kiln.limitations.length}</strong><span class="glance-label">known ${kiln.limitations.length === 1 ? "gap" : "gaps"}`);
    expect(html).toContain(`${kiln.measuredAt.date}</strong><span class="glance-label">Measured at <code>${kiln.measuredAt.sha}</code>`);
  });

  it("stamps each page with its own measurement, falling back to the seed snapshot", () => {
    // Kiln was re-measured in the third pass; Lattice still rests on the seed numbers.
    const lattice = models.find(m => m.slug === "lattice")!;
    expect(raw("lattice").measuredAt).toBeUndefined();
    expect(lattice.measuredAt).toEqual(MEASURED_AT);
    expect(kiln.measuredAt.date > MEASURED_AT.date).toBe(true);
    for (const model of [kiln, lattice]) {
      const full = page0(model);
      const page = strip(full);
      expect(page).toContain(`${model.measuredAt.date}</strong><span class="glance-label">Measured at <code>${model.measuredAt.sha}</code>`);
      expect(full).toContain(`<p class="asof">As of <a href="https://github.com/adhithyan15/coding-adventures/commit/${model.measuredAt.sha}"><code>${model.measuredAt.sha}</code></a>, ${model.measuredAt.date}.</p>`);
    }
  });

  it("never stamps a page earlier than the newest work it cites", () => {
    // A record that cites a pull request merged after its stamp was edited
    // without being re-measured, so its "As of" line would understate it.
    for (const model of models) {
      for (const entry of model.timeline) {
        expect(`${model.slug} #${entry.pr} ${entry.date}`).toBe(`${model.slug} #${entry.pr} ${entry.date <= model.measuredAt.date ? entry.date : `after ${model.measuredAt.date}`}`);
      }
    }
  });

  it("links every cell to a section that exists on the page", () => {
    for (const model of models) {
      const page = page0(model);
      for (const [, href] of strip(page).matchAll(/<a class="glance-link" href="([^"]+)"/g)) {
        if (href.startsWith("#")) expect(page).toContain(`id="${href.slice(1)}"`);
        else expect(href).toBe(`${BASE}/products/#status-key`);
      }
    }
    const withGaps = strip(page0(kiln));
    expect(withGaps).toContain('<a class="glance-link" href="#not-done">');
  });

  it("does not link to a limitations section a product without gaps does not have", () => {
    const none = { ...kiln, limitations: [] };
    const page = page0(none);
    expect(page).not.toContain('id="not-done"');
    expect(strip(page)).not.toContain("#not-done");
    expect(strip(page)).toContain('<div class="glance-link"><strong class="glance-value">0</strong><span class="glance-label">known gaps</span></div>');
  });

  it("reflows to two columns at the narrowest width", async () => {
    const sheet = await readFile(new URL("./products.css", import.meta.url), "utf8");
    expect(sheet).toMatch(/\.glance-grid \{[^}]*repeat\(auto-fit, minmax\(min\(100%, 8\.5rem\), 1fr\)\)/);
  });
});

describe("existsAtHead", () => {
  it("answers from git HEAD for files and directories, not the filesystem", () => {
    expect(existsAtHead(repoRoot, resolve(repoRoot, "code/sites/products/claims.ts"))).toBe(true);
    expect(existsAtHead(repoRoot, resolve(repoRoot, "code/sites/products"))).toBe(true);
    expect(existsAtHead(repoRoot, resolve(repoRoot, "code/sites/products/no-such-file.ts"))).toBe(false);
  });
  it("refuses paths outside the repository", () => {
    expect(existsAtHead(repoRoot, resolve(repoRoot, "..", "elsewhere"))).toBe(false);
  });
});

describe("published build report", () => {
  const outputs = [
    describeOutput("/products/index.html", "<p>a</p>"),
    describeOutput("/products/x/index.html", "<p>b</p>"),
  ];
  it("hashes the exact UTF-8 bytes and is order-independent", () => {
    expect(outputs[0]).toEqual({
      path: "products/index.html",
      bytes: 8,
      sha256: createHash("sha256").update("<p>a</p>").digest("hex"),
    });
    expect(reportJson(buildReport([...outputs].reverse()))).toBe(reportJson(buildReport(outputs)));
  });
  it("changes its content id when any page changes", () => {
    const changed = [outputs[0]!, describeOutput("/products/x/index.html", "<p>c</p>")];
    expect(buildReport(changed).contentId).not.toBe(buildReport(outputs).contentId);
  });
  it("carries no timings, absolute paths or machine data", () => {
    const text = reportJson(buildReport(outputs));
    expect(text).not.toMatch(/\/Users\/|\/home\/|[A-Za-z]:\\|"ms"|elapsed|duration|hostname/i);
  });
  it("is linked from the footer of the catalog and every product page", () => {
    const css = "";
    expect(renderCatalog(models, css)).toContain('href="/coding-adventures/products/build-report/"');
    for (const model of models) {
      expect(renderProductPage(model, models, css, undefined, null, fakeAssets(model))).toContain('href="/coding-adventures/products/build-report/"');
    }
  });
});

describe("build-tool source-input registry", () => {
  it("lists every data file, its identity sidecar, every prose page, the wayback collection and the stylesheet", async () => {
    const registryPath = resolve(repoRoot, "code/specs/fixtures/build-tool-v1/language-source-input-registry.json");
    const registry = JSON.parse(await readFile(registryPath, "utf8")) as {
      languages: { package_exact_inputs?: { package_root: string; paths: string[] }[] }[];
    };
    const entry = registry.languages
      .flatMap(language => language.package_exact_inputs ?? [])
      .find(candidate => candidate.package_root === "code/sites/products");
    const listed = new Set(entry?.paths ?? []);
    // Prose pages are read by the render stage directly, so they have no identity sidecar.
    const pageFiles = (await readdir(new URL("pages/", dataDir))).filter(name => name.endsWith(".page")).sort();
    const expected = [
      "products.css",
      // The wayback collection is read by the render stage too: one file, no sidecar.
      "data/wayback.collection",
      ...files.flatMap(name => [`data/${name}`, `data/.${name}.id.json`]),
      ...pageFiles.map(name => `data/pages/${name}`),
    ];
    const missing = expected.filter(path => !listed.has(path));
    expect(
      missing,
      "Adding a product page requires adding its two data files (a prose page, one file) to the typescript-products-site-authored-inputs " +
        "entry in code/specs/fixtures/build-tool-v1/language-source-input-registry.json, mirroring it into the " +
        "build-tool projections, and running: python3 code/scripts/build_tool_conformance.py sync-boundary",
    ).toEqual([]);
    expect([...listed].sort()).toEqual([...expected].sort());
  });
});

describe("screenshots (PF01 section 7)", () => {
  const venture = models.find(model => model.slug === "venture")!;
  const good = () => structuredClone(raw("venture"));
  const withShot = (changes: Record<string, unknown>) => {
    const bad = good();
    bad.screenshots[0] = { ...bad.screenshots[0], ...changes };
    return bad;
  };
  const dir = "code/sites/products/data/screenshots/venture/";

  it("parses Venture's historical capture and synthetic layout screenshots with purpose-matched evidence", () => {
    const historical = venture.screenshots.find(shot => shot.src.endsWith("/historical-cern-project.png"));
    expect(historical).toBeDefined();
    expect(historical!.command).toContain("capture_historical_cern");
    expect(historical!.caption).toContain("http://info.cern.ch/hypertext/WWW/TheProject.html");
    expect(historical!.caption).toContain("2013 archive response");
    expect(historical!.caption).toContain("page-only frame");
    expect(historical!.caption).not.toMatch(/synthetic font/i);
    expect(historical!.alt.length).toBeGreaterThan(20);
    expect(historical!.width).toBe(800);
    expect(historical!.height).toBe(600);

    const layoutFixtures = venture.screenshots.filter(shot => shot !== historical);
    expect(layoutFixtures).toHaveLength(4);
    for (const shot of layoutFixtures) {
      expect(shot.width).toBe(240);
      expect(shot.height).toBe(120);
    }
    for (const shot of venture.screenshots) {
      expect(shot.src.startsWith(dir)).toBe(true);
      expect(shot.commit).toMatch(/^[0-9a-f]{7,40}$/);
    }
    for (const shot of layoutFixtures) {
      expect(shot.command).toContain("--example capture");
      expect(shot.caption).toMatch(/synthetic font/);
    }
    expect(models.find(model => model.slug === "kiln")!.screenshots).toEqual([]);
  });

  it("matches each file on disk: tracked, a real PNG, and the declared size", async () => {
    expect(lintProduct(venture, { repoRoot })).toEqual([]);
    for (const shot of venture.screenshots) {
      const bytes = await readFile(resolve(repoRoot, shot.src));
      expect([...bytes.subarray(0, 8)]).toEqual([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
      expect(bytes.readUInt32BE(16)).toBe(shot.width);
      expect(bytes.readUInt32BE(20)).toBe(shot.height);
      expect(bytes.length).toBeLessThan(150_000);
    }
  });

  it("rejects unsafe or malformed entries", () => {
    for (const src of ["/etc/passwd", `${dir}../x.png`, "..\\x.png", "code/sites/products/data/screenshots/lattice/x.png", `${dir}sub/x.png`, dir]) {
      expect(() => parseProductModel(withShot({ src }))).toThrow(/src/);
    }
    for (const name of ["x.gif", "x.webp", "x.html", "x"]) {
      expect(() => parseProductModel(withShot({ src: `${dir}${name}` }))).toThrow(/must end in/);
    }
    for (const ok of ["x.png", "x.svg", "x.jpg", "x.jpeg", "X.PNG"]) {
      expect(() => parseProductModel(withShot({ src: `${dir}${ok}` }))).not.toThrow();
    }
    expect(() => parseProductModel(withShot({ alt: "" }))).toThrow(/alt must be a non-empty string/);
    const noAlt = good(); delete noAlt.screenshots[0].alt;
    expect(() => parseProductModel(noAlt)).toThrow(/missing required field "alt"/);
    expect(() => parseProductModel(withShot({ commit: "main" }))).toThrow(/commit must be 7 to 40 lowercase hex/);
    expect(() => parseProductModel(withShot({ command: " " }))).toThrow(/command must be a non-empty string/);
    expect(() => parseProductModel(withShot({ width: 0 }))).toThrow(/width must be a positive integer/);
    expect(() => parseProductModel(withShot({ extra: 1 }))).toThrow(/unknown field/);
    expect(() => parseProductModel({ ...good(), screenshots: [] })).toThrow(/must not be empty/);
    const twice = good(); twice.screenshots.push(twice.screenshots[0]);
    expect(() => parseProductModel(twice)).toThrow(/listed twice/);
  });

  it("flags a screenshot that is not tracked", () => {
    expect(lintProduct(venture, { repoRoot, exists: () => false }).join()).toMatch(/screenshots\/venture\/grid-areas\.png/);
  });

  it("renders a figure per screenshot with size, lazy loading, caption and recipe", () => {
    const placeholders = new Map(venture.screenshots.map((shot, i) => [shot.src, `forme-asset:id-${i}`]));
    const html = renderProductPage(venture, models, "", undefined, null, placeholders);
    const first = venture.screenshots[0]!;
    expect(html).toContain(
      `<img src="forme-asset:id-0" alt="${first.alt}" width="${first.width}" height="${first.height}" loading="lazy"`,
    );
    expect(html.match(/<figure class="screenshot">/g)!.length).toBe(venture.screenshots.length);
    expect(html).toContain("synthetic font");
    expect(html).toContain(first.commit);
    expect(html).not.toMatch(/<img[^>]*style=/);
    const without = renderProductPage(kiln, models, "");
    expect(without).not.toContain("screenshot");
  });

  it("refuses to render a screenshot the asset stages did not resolve", () => {
    expect(() => renderProductPage(venture, models, "")).toThrow(/was not resolved by the asset stages/);
  });

  it("styles screenshots without inline styles", async () => {
    const css = await readFile(new URL("./products.css", import.meta.url), "utf8");
    expect(css).toMatch(/\.screenshot img \{[^}]*max-width: 100%;[^}]*height: auto/);
  });
});
