/**
 * render-products.ts — Forme stage: product models → static HTML pages.
 *
 * Emits the catalog (`/products/index.html`) and one page per product
 * (`/products/<slug>/index.html`).  Output is plain semantic HTML plus one
 * inline stylesheet: no scripts, no inline event handlers, no remote
 * resources, so it works under a strict Content-Security-Policy and with
 * JavaScript disabled.
 *
 * Page anatomy (PF00 §5.3), each section a labelled landmark region:
 *
 *   hero            name, pitch, status and evidence badges
 *   why             why we built it
 *   how             how it works and the key decisions
 *   try-it          a demo link plus commands with expected output
 *   evidence        every badge with its path, "as of <sha>"
 *   not-done        what is not done yet (required below Live)
 *   lego            built from / used by
 *   timeline        key pull requests
 *   source          source paths
 *   posts           related posts
 *
 * Rendering is a pure function of the models, so the stage is deterministic:
 * pages are sorted by slug and nothing reads a clock.
 */

import { readFile, readdir } from "node:fs/promises";
import { resolve } from "node:path";
import {
  KERNEL_API_VERSION,
  Kinds,
  streamOf,
  type ContentNode,
  type PageMeta,
  type RenderedPage,
} from "@coding-adventures/forme-types";
import { createOutputProvenance } from "@coding-adventures/forme-identity";
import { defineStage } from "@coding-adventures/forme-stage";
import { REPORT_JSON_ROUTE, REPORT_PAGE_ROUTE, REPORT_SLUG, buildReport, describeOutput, reportJson, type PublishedBuildReport } from "./build-report.ts";
import { BASE, FORME_LINK, REPO_URL, SITE_ORIGIN, attr, document, html, preOpen, statusGlyph } from "./site-shell.ts";
import { parsePageModel, type PageModel } from "./page-model.ts";
import { WAYBACK_ROUTE, WAYBACK_SLUG, parseWaybackCollection, waybackEntries, type WaybackCollection } from "./wayback-model.ts";
import { renderWayback, renderWaybackSubpage } from "./render-wayback.ts";
import { pageDescription, plain, renderPage } from "./render-pages.ts";
import { readLessons, repoLessonIo } from "./lessons.ts";
import { loadStats } from "./stats.ts";
import { NOW_BUILDING_PAGE } from "./now-building-page.ts";
import { NO_ACTIVITY, loadActivity, type ActivityContext } from "./activity.ts";
import { loadWordlist } from "./claims.ts";
import { renderRecentActivity } from "./render-activity.ts";
import { gitRepoIo } from "./docs-generators.ts";
import { docsHref, docsInventory, docsRoutes, renderDocs } from "./render-docs.ts";
import { createSiteDiagrams, diagramRoute } from "./diagrams.ts";
import { BADGES, DATA_ROOT, LINES, STATUSES, STATUS_MEANINGS, lineId, parseProductModel, type ProductModel } from "./model.ts";
import { indexPackages, loadPackages, parsePackages, slugsOfLine, type PackagesIndex } from "./packages-model.ts";
import { createTranspilerLatticeCompiler } from "@coding-adventures/forme-style-lattice/src/transpiler.ts";
import { loadSiteCss } from "./site-styles.ts";
import { PACKAGES_ROUTE, packageRoutes, productPackageLinks, renderPackages } from "./render-packages.ts";

export { BASE, FORME_LINK, REPO_URL, SITE_ORIGIN };

interface RenderProductsConfig {
  readonly cssPath: string;
  /** Lattice sources compiled in front of `cssPath` (tokens.lattice); see site-styles.ts. */
  readonly latticePaths?: readonly string[];
  /** Directory of `*.page` prose pages. */
  readonly pagesDir: string;
  /** The wayback collection (`data/wayback.collection`), rendered at /products/wayback/. */
  readonly waybackPath: string;
  /** Directory holding portfolio-stats.json and ci-time-series.json. */
  readonly statsDir: string;
  readonly activityDir?: string;
  /**
   * Render the package pages (PF-020b) for only the packages of this product line
   * (the staged rollout), or for every package when null.
   */
  readonly packagesLine?: string | null;
  /** Repository root, where `git ls-files lessons.d` is asked. */
  readonly repoRoot: string;
  /**
   * Digest of the repository state the stage reads (repo-state.ts).  The stage
   * does not use the value; it is part of the configuration so that Forme's
   * cache sees a change when a docs source, manifest or spec changes.
   */
  readonly repoStateDigest?: string;
}

const renderProducts = defineStage({
  name: "@coding-adventures/site-products-render",
  version: "0.1.0",
  apiVersion: KERNEL_API_VERSION,
  description: "Render the product catalog and one page per product.",
  consumes: streamOf(Kinds.ContentNode),
  produces: streamOf(Kinds.RenderedPage),
  capabilities: ["storage:read"],
  configSchema: {
    type: "object",
    required: ["cssPath", "pagesDir", "waybackPath", "statsDir", "repoRoot"],
    properties: {
      cssPath: { type: "string" },
      latticePaths: { type: "array", items: { type: "string" } },
      pagesDir: { type: "string" },
      waybackPath: { type: "string" },
      statsDir: { type: "string" },
      activityDir: { type: "string" },
      packagesLine: { type: ["string", "null"] },
      repoRoot: { type: "string" },
      repoStateDigest: { type: "string" },
    },
  },
  async *run(rawInput, rawConfig, ctx) {
    const config = rawConfig as RenderProductsConfig;
    if (typeof config?.cssPath !== "string" || config.cssPath.length === 0) {
      throw new Error("site-products-render: config.cssPath must be a non-empty string");
    }
    // The reader is scoped to exactly the files the config names: the CSS
    // fallback and the Lattice sources. Anything else is refused, so the
    // style loader cannot be talked into reading another file.
    const latticePaths = config.latticePaths ?? [];
    const readable = new Set([config.cssPath, ...latticePaths].map(path => resolve(path)));
    const css = await loadSiteCss({
      cssPath: config.cssPath,
      latticePaths,
      readText: path => {
        const full = resolve(path);
        if (!readable.has(full)) return Promise.reject(new Error(`site-products-render: ${path} is not a configured style source`));
        return readFile(full, "utf8");
      },
      compiler: createTranspilerLatticeCompiler(),
    });
    if (/<\/style/i.test(css)) throw new Error("site-products-render: CSS must not contain a closing style tag");

    // The catalog needs every product, so drain the stream first, then sort
    // by slug: output order never depends on file-system or stage timing.
    const nodes: ContentNode[] = [];
    for await (const node of rawInput as AsyncIterable<ContentNode>) {
      ctx.cancellation.throwIfCancelled();
      if (node.route === null) throw new Error(`site-products-render: ${node.sourcePath} has no canonical route`);
      nodes.push(node);
    }
    nodes.sort((a, b) => String(a.frontmatter.slug).localeCompare(String(b.frontmatter.slug)));
    const models = nodes.map(node => parseProductModel(node.frontmatter.product, node.sourcePath));

    if (models.some(model => model.slug === REPORT_SLUG)) {
      throw new Error(`site-products-render: "${REPORT_SLUG}" is reserved for the build report`);
    }
    if (models.some(model => model.slug === WAYBACK_SLUG)) {
      throw new Error(`site-products-render: "${WAYBACK_SLUG}" is reserved for the wayback collection page`);
    }
    // The wayback collection links some entries to product pages: every such
    // slug must be a real page, so the link can never dangle.
    const wayback = await loadWayback(config.waybackPath);
    for (const entry of waybackEntries(wayback)) {
      if (entry.product !== null && !models.some(model => model.slug === entry.product)) {
        throw new Error(`site-products-render: wayback entry ${entry.id} links product ${entry.product}, which has no page`);
      }
    }
    // Documentation sites (PF-021): products with a `docs` list.  The "Built with
    // Forme" generator needs to know every route this site publishes, so the
    // inventory is assembled from the models before any docs page is rendered.
    const pagesList = [...await loadPages(config.pagesDir), NOW_BUILDING_PAGE];
    const waybackRoutes = [`/${WAYBACK_ROUTE}/index.html`, ...wayback.sections.flatMap(section => section.subpage === null ? [] : [`/${WAYBACK_ROUTE}/${section.subpage}/index.html`])];
    // The package pages (PF-020b): generated data read from the shared data directory.
    const packagesData = parsePackages(loadPackages(config.statsDir));
    const scope = config.packagesLine === undefined || config.packagesLine === null ? null : slugsOfLine(config.packagesLine, models, packagesData);
    const packages = indexPackages(packagesData, models, scope);
    const scopeNote = scope === null ? null : `This is the first stage of the rollout: only the ${packages.data.packages.length} packages of the ${config.packagesLine} product line have pages so far.`;
    const inventory = {
      routes: [
        "/products/index.html", ...nodes.map(node => node.route!), ...waybackRoutes,
        ...pagesList.map(page => `/${page.route}/index.html`), ...docsRoutes(models), ...packageRoutes(packages), REPORT_JSON_ROUTE, REPORT_PAGE_ROUTE,
      ].sort(),
      docs: docsInventory(models),
    };

    // The prose pages.  They read generated inputs (stats JSON, the lessons
    // that git tracks), so the build is a pure function of the repository.
    const { stats, ci } = loadStats(config.statsDir);
    const lessons = readLessons(repoLessonIo(resolve(config.repoRoot)));
    // Optional feed files (PF-019): absent in a plain checkout, written by the
    // deploy workflow.  A build without them is complete, just without a feed.
    const activity = loadActivity(config.activityDir ?? config.statsDir, loadWordlist());
    const published: ReturnType<typeof describeOutput>[] = [];
    const catalogHtml = renderCatalog(models, css);
    published.push(describeOutput("/products/index.html", catalogHtml));
    yield {
      route: "/products/index.html",
      html: catalogHtml,
      usedStyle: [],
      usedIslands: [],
      usedAssets: [],
      meta: meta("Products", "Every product in the Coding Adventures factory, grouped by product line, with its status and the evidence behind it.", `${SITE_ORIGIN}${BASE}/products/`),
      provenance: createOutputProvenance(nodes),
    } satisfies RenderedPage as never;

    for (const [index, node] of nodes.entries()) {
      const model = models[index]!;
      const placeholders = screenshotPlaceholders(node);
      const pageHtml = renderProductPage(model, models, css, activity, packages, placeholders);
      published.push(describeOutput(node.route!, pageHtml));
      yield {
        route: node.route!,
        html: pageHtml,
        usedStyle: [],
        usedIslands: [],
        usedAssets: node.assetRefs.filter(ref => ref.role === "image").map(ref => ref.id),
        meta: meta(model.name, model.pitch, `${SITE_ORIGIN}${BASE}/products/${model.slug}/`),
        provenance: createOutputProvenance([node]),
      } satisfies RenderedPage as never;
    }

    const waybackHtml = renderWayback(wayback, css);
    published.push(describeOutput("/products/wayback/index.html", waybackHtml));
    yield {
      route: "/products/wayback/index.html",
      html: waybackHtml,
      usedStyle: [],
      usedIslands: [],
      usedAssets: [],
      meta: meta(wayback.title, wayback.description, `${SITE_ORIGIN}${BASE}/${wayback.route}/`),
      provenance: createOutputProvenance(nodes),
    } satisfies RenderedPage as never;

    // Wayback sections that live on their own page (the gate-level zoo).
    for (const section of wayback.sections) {
      if (section.subpage === null) continue;
      const route = `/${wayback.route}/${section.subpage}/index.html`;
      const subpageHtml = renderWaybackSubpage(wayback, section, css);
      published.push(describeOutput(route, subpageHtml));
      yield {
        route,
        html: subpageHtml,
        usedStyle: [],
        usedIslands: [],
        usedAssets: [],
        meta: meta(section.title, section.intro, `${SITE_ORIGIN}${BASE}/${wayback.route}/${section.subpage}/`),
        provenance: createOutputProvenance(nodes),
      } satisfies RenderedPage as never;
    }

    // The documentation sites.
    const repoIo = gitRepoIo(resolve(config.repoRoot));
    const diagrams = createSiteDiagrams(repoIo);
    const docsPages = models.some(model => model.docs.length > 0)
      ? renderDocs(models, repoIo, inventory, css, diagrams)
      : [];
    for (const docs of docsPages) {
      published.push(describeOutput(docs.route, docs.html));
      yield {
        route: docs.route,
        html: docs.html,
        usedStyle: [],
        usedIslands: [],
        usedAssets: [],
        meta: meta(docs.title, docs.description, docs.canonicalUrl),
        provenance: createOutputProvenance(nodes),
      } satisfies RenderedPage as never;
    }

    // The diagram images the docs pages reference (MD05): content-hash named SVG routes.
    for (const asset of diagrams.assets()) {
      const route = diagramRoute(asset.fileName);
      published.push(describeOutput(route, asset.svg));
      yield {
        route,
        html: asset.svg,
        usedStyle: [],
        usedIslands: [],
        usedAssets: [],
        meta: meta("Diagram", "A diagram drawn at build time from Mermaid source.", `${SITE_ORIGIN}${BASE}${route}`),
        provenance: createOutputProvenance(nodes),
      } satisfies RenderedPage as never;
    }

    // The package pages: the index, one page per first letter, one page per package.
    for (const page of renderPackages(packages, models, css, scopeNote)) {
      published.push(describeOutput(page.route, page.html));
      yield {
        route: page.route,
        html: page.html,
        usedStyle: [],
        usedIslands: [],
        usedAssets: [],
        meta: meta(page.title, page.description, page.canonicalUrl),
        provenance: createOutputProvenance(nodes),
      } satisfies RenderedPage as never;
    }

    // The prose pages (inputs were loaded above).
    for (const page of pagesList) {
      const pageHtml = renderPage(page, { css, stats, ci, lessons, activity });
      published.push(describeOutput(`/${page.route}/index.html`, pageHtml));
      yield {
        route: `/${page.route}/index.html`,
        html: pageHtml,
        usedStyle: [],
        usedIslands: [],
        usedAssets: [],
        meta: meta(plain(page.title), pageDescription(page), `${SITE_ORIGIN}${BASE}/${page.route}/`),
        provenance: createOutputProvenance(nodes),
      } satisfies RenderedPage as never;
    }

    // The sanitised build report, published as two more routes (see
    // build-report.ts for why it is produced here and not by verify.ts).
    const report = buildReport(published);
    const reportMeta = meta("Build report", "The Forme build report for this site: stage list and the sha256 of every page.", `${SITE_ORIGIN}${BASE}/products/build-report/`);
    yield {
      route: REPORT_JSON_ROUTE,
      html: reportJson(report),
      usedStyle: [],
      usedIslands: [],
      usedAssets: [],
      meta: reportMeta,
      provenance: createOutputProvenance(nodes),
    } satisfies RenderedPage as never;
    yield {
      route: REPORT_PAGE_ROUTE,
      html: renderBuildReportPage(report, css),
      usedStyle: [],
      usedIslands: [],
      usedAssets: [],
      meta: reportMeta,
      provenance: createOutputProvenance(nodes),
    } satisfies RenderedPage as never;
  },
});

function meta(title: string, description: string, canonicalUrl: string): PageMeta {
  const full = `${title} · Coding Adventures products`;
  return {
    title: full,
    description,
    canonicalUrl,
    openGraph: { type: "website", title: full, description, url: canonicalUrl },
    structured: [],
    extra: { generator: "Forme" },
  } as PageMeta;
}

// ─── pages ──────────────────────────────────────────────────────────────

/** Read and validate every `*.page` file, sorted by file name; routes must be unique. */
export async function loadPages(dir: string): Promise<PageModel[]> {
  const names = (await readdir(resolve(dir))).filter(name => name.endsWith(".page")).sort();
  const pages: PageModel[] = [];
  for (const name of names) {
    const raw = JSON.parse(await readFile(resolve(dir, name), "utf8"));
    const page = parsePageModel(raw, name);
    if (pages.some(other => other.route === page.route)) throw new Error(`${name}: duplicate route ${page.route}`);
    if (page.route === "products" || page.route.startsWith("products/")) throw new Error(`${name}: route ${page.route} belongs to the product pages`);
    pages.push(page);
  }
  return pages;
}

/** Read and validate the wayback collection. */
export async function loadWayback(path: string): Promise<WaybackCollection> {
  return parseWaybackCollection(JSON.parse(await readFile(resolve(path), "utf8")), path);
}

export function renderCatalog(models: readonly ProductModel[], css: string): string {
  const have = new Set(models.map(model => model.slug));
  const sections = LINES.map(line => {
    const id = lineId(line.name);
    const items = models.filter(model => model.line === line.name);
    // Products PF00 lists for this line that have no page yet, as plain text.
    const pending = line.planned.filter(name => !have.has(name));
    const cards = items.length === 0 ? "" : `<ul class="cards">${items.map(card).join("")}</ul>`;
    const status = pending.length === 0 ? "" : `<p class="empty">Product pages in progress: ${pending.map(name => html(name)).join(", ")}.</p>`;
    // The per-line count and live/ready/... breakdown come from the models, never typed by hand.
    const meta = items.length === 0 ? "" : `<p class="line-meta muted">${statusBreakdown(items)}</p>`;
    return `<section class="line" aria-labelledby="line-${id}"><h2 id="line-${id}">${html(line.name)} <span class="line-count"><span class="sr-only">${items.length} ${items.length === 1 ? "product" : "products"}</span><span aria-hidden="true">${items.length}</span></span></h2>${meta}${cards}${status}</section>`;
  }).join("\n    ");
  const main = `<main id="main">
    <header class="page-head"><h1>Products</h1>
    <p class="lede">What the factory has built, one page per product. Every page states its status and links the evidence, and anything below Live says what is not done yet. To see how the factory itself works, read <a href="${BASE}/factory/">How it's built</a>, or <a href="${BASE}/about/">About</a> for who maintains it.</p></header>
    ${liveNow(models)}
    <div class="callout-row">
    <p class="callout wayback-link"><span class="kicker">Collection</span><a href="${BASE}/products/wayback/"><strong>Wayback machine collection</strong></a>: old technology brought back to life, from ENIAC and EDSAC to gate-level CPUs, historical languages and the early web.</p>
    <p class="callout wayback-link"><span class="kicker">Reference</span><a href="${BASE}/${PACKAGES_ROUTE}/"><strong>Packages</strong></a>: a generated page for every package in the repository, with what is computed about it and what is still pending.</p>
    </div>
    ${statusKey()}
    ${sections}
  </main>`;
  return document({
    title: "Products · Coding Adventures",
    description: "Every product in the Coding Adventures factory, grouped by product line, with its status and the evidence behind it.",
    canonical: `${SITE_ORIGIN}${BASE}/products/`,
    css,
    body: main,
  });
}

/**
 * "Live now": the first thing a visitor wants from 51 cards is what they can
 * run today.  The strip lists exactly the models whose status is Live, in
 * catalog order, and the counts under it are tallied from the same models, so
 * neither can drift from the data (no number is typed by hand).  Everything is
 * static HTML: chips are plain links, the counts are plain text with the same
 * glyph + word badges the cards use, so status is never carried by colour alone.
 */
function liveNow(models: readonly ProductModel[]): string {
  const live = models.filter(model => model.status === "Live");
  const chips = live.length === 0
    ? `<p class="empty">Nothing is Live yet.</p>`
    : `<ul class="live-chips">${live.map(model => `<li><a href="${BASE}/products/${attr(model.slug)}/">${html(model.name)}</a></li>`).join("")}</ul>`;
  const counts = STATUSES.map(status => [status, models.filter(model => model.status === status).length] as const).filter(([, n]) => n > 0); // a "0 Spec" pill is noise
  return `<section class="live-now" aria-labelledby="live-now-title"><h2 id="live-now-title">Live now <span class="line-count"><span class="sr-only">${live.length} products</span><span aria-hidden="true">${live.length}</span></span></h2>
    ${chips}
    <ul class="status-counts" aria-label="Products by status">${counts.map(([status, n]) => `<li class="badge status status-${status.toLowerCase()}">${statusGlyph(status)}${n} ${html(status)}</li>`).join("")}</ul></section>`;
}

/** "3 live · 5 ready": the non-empty statuses of one product line, in status order. */
function statusBreakdown(items: readonly ProductModel[]): string {
  return STATUSES.map(status => [status, items.filter(model => model.status === status).length] as const)
    .filter(([, n]) => n > 0)
    .map(([status, n]) => `${n} ${html(status.toLowerCase())}`)
    .join(" · ");
}

/**
 * The status key: each status as its badge (symbol, word and tint) with its
 * PF00 §2.1 meaning, laid out compactly (see .status-key-list).  The product
 * pages' status panel links here.
 */
function statusKey(): string {
  return `<section class="status-key" id="status-key" aria-labelledby="status-key-title"><h2 id="status-key-title">Status key</h2>
    <p class="muted">Every product has exactly one status, shown as a symbol and a word, never by colour alone.</p>
    <ul class="status-key-list">${STATUSES.map(status => `<li><span class="badge status status-${status.toLowerCase()}">${statusGlyph(status)}${html(status)}</span> <span>${html(STATUS_MEANINGS[status])}</span></li>`).join("")}</ul></section>`;
}

export function renderBuildReportPage(report: PublishedBuildReport, css: string): string {
  const stages = report.stages.map(stage => `<li><code>${html(stage.id)}</code> <span class="muted">${html(stage.stage)}</span></li>`).join("");
  const rows = report.outputs.map(output => `<tr><td><code>${html(output.path)}</code></td><td>${output.bytes}</td><td><code>${html(output.sha256)}</code></td></tr>`).join("\n");
  const main = `<main id="main">
    <header class="page-head"><h1>Build report</h1>
    <p class="lede">This site is built by Forme. The report lists the pipeline stages and the sha256 of every page, so a reader can check the bytes they were served. The same data is available as <a href="${BASE}${REPORT_JSON_ROUTE}">JSON</a>. No timings or machine details are recorded, so two clean builds publish the same report.</p></header>
    <section aria-labelledby="report-id"><h2 id="report-id">Content id</h2><p><code>${html(report.contentId)}</code></p></section>
    <section aria-labelledby="report-stages"><h2 id="report-stages">Stages</h2><ol>${stages}</ol></section>
    <section aria-labelledby="report-outputs"><h2 id="report-outputs">Outputs</h2>
    <table><thead><tr><th scope="col">Path</th><th scope="col">Bytes</th><th scope="col">sha256</th></tr></thead><tbody>
${rows}
    </tbody></table></section>
  </main>`;
  return document({
    title: "Build report · Coding Adventures products",
    description: "The Forme build report for this site: stage list and the sha256 of every page.",
    canonical: `${SITE_ORIGIN}${BASE}/products/build-report/`,
    css,
    body: main,
  });
}

function card(model: ProductModel): string {
  // Status leads (glyph + word, tinted, plus a status-coloured top border), the pitch
  // is clamped to three lines by CSS, and the evidence pills sit at the card's bottom.
  const lower = model.status.toLowerCase();
  const evidence = evidenceBadges(model);
  return `<li class="card card-${lower}"><p class="card-status status-${lower}">${statusGlyph(model.status)}<span class="sr-only">Status: </span>${html(model.status)}</p>
    <h3><a href="${BASE}/products/${attr(model.slug)}/">${html(model.name)}</a></h3>
    <p class="card-pitch">${html(model.pitch)}</p>${evidence === "" ? "" : `
    <ul class="badges" aria-label="Evidence">${evidence}</ul>`}</li>`;
}

/**
 * Map each screenshot's repository path to the `forme-asset:<id>` placeholder
 * Forme's emitter rewrites to the content-hashed public URL.  The ids come from
 * the AssetRefs that the resolve-assets stage attached to the page's node, so
 * a screenshot the pipeline did not resolve is a build error, never a broken
 * image on the live site.
 */
export function screenshotPlaceholders(node: ContentNode): ReadonlyMap<string, string> {
  const placeholders = new Map<string, string>();
  for (const ref of node.assetRefs) {
    if (ref.role === "image" && ref.sourcePath !== undefined) {
      placeholders.set(`${DATA_ROOT}/${ref.sourcePath}`, `forme-asset:${encodeURIComponent(ref.id)}`);
    }
  }
  return placeholders;
}

export function renderProductPage(model: ProductModel, all: readonly ProductModel[], css: string, activity: ActivityContext = NO_ACTIVITY, packages: PackagesIndex | null = null, assets: ReadonlyMap<string, string> = new Map()): string {
  const known = new Set(all.map(item => item.slug));
  const line = LINES.find(item => item.name === model.line)!;
  const sections: string[] = [];

  if (model.showcase !== undefined) {
    sections.push(section("benefits", "Why it matters", `<div class="benefit-grid">${model.showcase.benefits.map((card, i) =>
      `<div class="benefit-card"><p class="benefit-number" aria-hidden="true">0${i + 1}</p><h3>${html(card.title)}</h3><p>${html(card.body)}</p></div>`).join("")}</div>`));
  }
  sections.push(section("why", "Why we built it", paragraphs([model.why])));
  sections.push(section("how", "How it works", paragraphs(model.how)));
  sections.push(section("try-it", "Try it", tryIt(model)));
  if (model.screenshots.length > 0) {
    sections.push(section("screenshots", "What it renders today", screenshotFigures(model, assets)));
  }
  sections.push(section("evidence", "Evidence", `<p class="asof">As of ${commitLink(model.measuredAt.sha)}, ${html(model.measuredAt.date)}.</p>
    <ul class="evidence">${model.evidence.map(e => `<li>${evidenceBadge(e.badge, "span")} <span>${html(e.note)}</span> ${sourceLink(e.path)}</li>`).join("")}</ul>`));
  if (model.limitations.length > 0) {
    sections.push(section("not-done", "What is not done yet", `<ul>${model.limitations.map(item => `<li>${html(item)}</li>`).join("")}</ul>`));
  }
  sections.push(section("lego", "Built from and used by", `<div class="two-col">
    <div><h3>Built from</h3>${linkList(model.builtFrom, known, "Nothing recorded yet.")}</div>
    <div><h3>Used by</h3>${linkList(model.usedBy, known, "Nothing recorded yet.")}</div></div>${packages === null ? "" : productPackageLinks(model.slug, packages)}`));
  if (model.timeline.length > 0) {
    sections.push(section("timeline", "Timeline", `<ol class="timeline">${model.timeline.map(t =>
      `<li><time datetime="${attr(t.date)}">${html(t.date)}</time> <a href="${REPO_URL}/pull/${t.pr}">#${t.pr}</a> ${html(t.note)}</li>`).join("")}</ol>`));
  }
  const recent = renderRecentActivity(model.slug, activity);
  if (recent !== null) sections.push(section("recent", "Recent activity", recent));
  sections.push(section("source", "Source paths", `<ul class="paths">${model.paths.map(p => `<li>${sourceLink(p)}</li>`).join("")}</ul>`));
  sections.push(section("posts", "Related posts", model.posts.length === 0
    ? `<p class="empty">No related posts yet.</p>`
    : `<ul>${model.posts.map(id => `<li><a href="${BASE}/blog/${attr(id)}.html">${html(id)}</a></li>`).join("")}</ul>`));

  const main = `<main id="main">
    <article>
    ${model.showcase === undefined ? `<header class="hero"><p class="crumb kicker"><a href="${BASE}/products/">Products</a> / ${html(line.name)}</p>
    <div class="hero-grid"><div class="hero-copy"><h1>${html(model.name)}</h1>
    <p class="lede">${html(model.pitch)}</p>${evidenceList(model)}${model.docs.length === 0 ? "" : `
    <p><a class="button" href="${docsHref(model.slug, null)}">Read the ${html(model.name)} docs</a></p>`}</div>
    ${statusPanel(model)}</div></header>` : showcaseHero(model, line.name)}
    ${atAGlance(model)}
    ${sections.join("\n    ")}
    </article>
  </main>`;
  return document({
    title: `${model.name} · Coding Adventures products`,
    description: model.pitch,
    canonical: `${SITE_ORIGIN}${BASE}/products/${model.slug}/`,
    css,
    body: main,
  });
}

/**
 * The "At a glance" strip, directly under the hero: one cell per evidence
 * badge kind present (with its count), the number of known gaps and when the
 * evidence was measured.  The status is not repeated here: the hero's status
 * panel already leads with it.  Every cell links to the section that backs
 * it up.  A product with no limitations has no "not-done" section, so its
 * "0 known gaps" cell is plain text rather than a dangling link.
 */
export function atAGlance(model: ProductModel): string {
  const cell = (href: string | null, value: string, label: string, valueClass = ""): string => {
    const inner = `<strong class="glance-value${valueClass}">${value}</strong><span class="glance-label">${label}</span>`;
    return `<li class="glance-cell">${href === null ? `<div class="glance-link">${inner}</div>` : `<a class="glance-link" href="${href}">${inner}</a>`}</li>`;
  };
  const counts = BADGES.map(badge => [badge, model.evidence.filter(e => e.badge === badge).length] as const).filter(([, n]) => n > 0);
  const gaps = model.limitations.length;
  const cells = [
    ...counts.map(([badge, n]) => cell("#evidence", String(n), `${html(badge)}<span class="sr-only"> evidence ${n === 1 ? "item" : "items"}</span>`)),
    cell(gaps > 0 ? "#not-done" : null, String(gaps), `known ${gaps === 1 ? "gap" : "gaps"}`),
    cell("#evidence", html(model.measuredAt.date), `Measured at <code>${html(model.measuredAt.sha)}</code>`, " glance-text"),
  ];
  return `<section class="glance" aria-labelledby="glance-title"><h2 id="glance-title" class="glance-title kicker">At a glance</h2>
    <ul class="glance-grid">${cells.join("")}</ul></section>`;
}

/** A data-driven introduction: no product-specific claims or I/O in the renderer. */
function showcaseHero(model: ProductModel, line: string): string {
  const copy = model.showcase!;
  return `<header class="hero showcase">
    <p class="crumb kicker"><a href="${BASE}/products/">Products</a> / ${html(line)}</p>
    <div class="showcase-grid"><div class="showcase-copy">
      <p class="showcase-wordmark">${html(model.name)}<span class="showcase-dot" aria-hidden="true">.</span></p>
      <p class="showcase-eyebrow">${html(copy.eyebrow)}</p>
      <h1>${html(copy.headline)}</h1><p class="showcase-summary">${html(copy.summary)}</p>
      <div class="showcase-actions">${model.docs.length === 0 ? "" : `<a class="button" href="${docsHref(model.slug, null)}">Explore the docs</a>`}
      ${model.demo.kind === "none" ? "" : `<a class="showcase-secondary" href="${attr(model.demo.href)}">${html(model.demo.label)}</a>`}</div>
    </div><aside class="showcase-flow" aria-labelledby="delivery-title">
      <p class="showcase-eyebrow">From source to delivery</p><h2 id="delivery-title">A page takes shape.</h2>
      <ol>${copy.workflow.map((step, i) => `<li><span class="flow-index" aria-hidden="true">0${i + 1}</span><div><h3>${html(step.title)}</h3><p>${html(step.body)}</p></div></li>`).join("")}</ol>
    </aside></div>${statusPanel(model)}${evidenceList(model)}
  </header>`;
}

/**
 * One `<figure>` per screenshot.  `width` and `height` are the intrinsic pixel
 * size (they reserve space and prevent layout shift); the stylesheet scales the
 * image with `max-width: 100%; height: auto`, so no inline style is needed and a
 * strict Content-Security-Policy still holds.  The commit and command are shown
 * so a reader can regenerate the picture themselves.
 */
function screenshotFigures(model: ProductModel, assets: ReadonlyMap<string, string>): string {
  return model.screenshots.map(shot => {
    const placeholder = assets.get(shot.src);
    if (placeholder === undefined) {
      throw new Error(`site-products-render: ${model.slug} screenshot ${shot.src} was not resolved by the asset stages`);
    }
    return `<figure class="screenshot"><img src="${attr(placeholder)}" alt="${attr(shot.alt)}" width="${shot.width}" height="${shot.height}" loading="lazy" decoding="async">
      <figcaption>${html(shot.caption)} <span class="recorded">Captured at <code>${html(shot.commit)}</code> with <code>${html(shot.command)}</code></span></figcaption></figure>`;
  }).join("");
}

function tryIt(model: ProductModel): string {
  const demo = model.demo.kind === "none"
    ? ""
    : `<p><a class="button" href="${attr(model.demo.href)}">${html(model.demo.label)}</a></p>`;
  // Every command on every page has the same provenance (written by hand from the PF00
  // audit, not run by CI), so that sentence is said once above the list instead of under
  // each command.  The "$" bar is decoration (aria-hidden): the pre already has its own
  // accessible name, and a screen reader should not read a prompt that is not part of the command.
  const note = model.commands.length === 0 ? "" : `<p class="recorded">Recorded by hand from the PF00 audit; CI does not run these commands yet.</p>`;
  const commands = model.commands.map(c => `<figure class="command"><div class="term"><span class="term-bar" aria-hidden="true">$</span>${preOpen("Terminal command")}<code>${html(c.cmd)}</code></pre></div>
      <figcaption><strong>Expected:</strong> ${html(c.expected)}</figcaption></figure>`).join("");
  return demo + note + commands || `<p class="empty">No commands recorded yet.</p>`;
}

/** Entries are product slugs (PF01); link the ones that have a page. */
function linkList(items: readonly string[], known: ReadonlySet<string>, empty: string): string {
  if (items.length === 0) return `<p class="empty">${html(empty)}</p>`;
  return `<ul>${items.map(slug => known.has(slug)
    ? `<li><a href="${BASE}/products/${attr(slug)}/">${html(slug)}</a></li>`
    : `<li>${html(slug)}</li>`).join("")}</ul>`;
}

/** Files have an extension in their last segment; directories do not. */
function sourceLink(path: string): string {
  const kind = /\.[A-Za-z0-9]+$/.test(path) ? "blob" : "tree";
  return `<a href="${REPO_URL}/${kind}/main/${attr(path)}"><code>${html(path)}</code></a>`;
}

/** A commit id links to the commit on GitHub; the id was validated as hex by the parser. */
function commitLink(sha: string): string {
  return `<a href="${REPO_URL}/commit/${attr(sha)}"><code>${html(sha)}</code></a>`;
}

function paragraphs(items: readonly string[]): string {
  return items.map(item => `<p>${html(item)}</p>`).join("");
}

function section(id: string, title: string, body: string): string {
  return `<section id="${id}" aria-labelledby="${id}-title"><h2 id="${id}-title">${html(title)}</h2>${body}</section>`;
}

/** Each distinct evidence badge once, as `<li>` pills (the status has its own panel / card line). */
function evidenceBadges(model: ProductModel): string {
  return [...new Set(model.evidence.map(e => e.badge))].map(badge => evidenceBadge(badge)).join("");
}

/** The hero's evidence pills as a list, or nothing when the product has no evidence. */
function evidenceList(model: ProductModel): string {
  const items = evidenceBadges(model);
  return items === "" ? "" : `
    <ul class="badges" aria-label="Evidence">${items}</ul>`;
}

/**
 * The hero's status panel: status is the most important fact on the page, so it
 * gets a large glyph + word (the word is the label, the glyph and the border
 * are reinforcement, never colour alone), the PF00 sentence that says what the
 * word promises, and this record's own measurement stamp (model.measuredAt, the
 * per-record date and commit).  The panel inherits the status colour from its
 * `status-*` class; the sentences are reset to the normal text colours so they
 * keep full contrast.
 */
function statusPanel(model: ProductModel): string {
  return `<div class="hero-status status-${model.status.toLowerCase()}">
    <p class="hero-status-word">${statusGlyph(model.status)}<span class="sr-only">Status: </span>${html(model.status)}</p>
    <p class="hero-status-meaning">${html(STATUS_MEANINGS[model.status])}</p>
    <p class="hero-status-stamp">Measured at <code>${html(model.measuredAt.sha)}</code>, ${html(model.measuredAt.date)}. <a href="${BASE}/products/#status-key">Status key</a></p></div>`;
}

function evidenceBadge(badge: string, tag: "li" | "span" = "li"): string {
  return `<${tag} class="badge evidence-badge"><span class="sr-only">Evidence: </span>${html(badge)}</${tag}>`;
}

export default renderProducts;
export { renderProducts };
