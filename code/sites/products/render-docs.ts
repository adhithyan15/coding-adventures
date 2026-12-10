/**
 * render-docs.ts — the documentation sites of PF-021: `/products/<slug>/docs/`.
 *
 * A product whose `.product` file has a `docs` list gets, under its page:
 *
 *   /products/<slug>/docs/            an index of the pages
 *   /products/<slug>/docs/<page>/     one page per docs entry
 *
 * Every page has a persistent sidebar of the product's docs pages (the current
 * one marked `aria-current="page"`), an "On this page" list built from the
 * page's own headings, stable `#id` anchors on every heading, and previous and
 * next links.  The content comes from repository Markdown (rendered by
 * docs-markdown.ts) or from a generator (docs-generators.ts).  No scripts: the
 * whole thing is HTML and CSS, so it works with JavaScript off, under a strict
 * Content-Security-Policy, and at a 360px viewport.
 *
 * Rendering has two phases, because a link in one page may point at a heading
 * on another:
 *
 *   1. prepare   read every source, parse it (the Forme markdown stage), select
 *                the named sections and number the headings; run the generators.
 *   2. render    with every page's heading ids known, rewrite links and write HTML.
 *
 * The result is a pure function of the repository files and the product
 * records, so two clean builds are byte-identical.
 */

import type { BlockNode } from "@coding-adventures/document-ast";
import { slugify } from "@coding-adventures/forme-doc-heading-anchors";
import { GENERATORS, type GeneratedPage, type RepoIo, type SiteInventory } from "./docs-generators.ts";
import { githubUrl, prepareBlocks, renderBlocks, type LinkContext, type PageHeading, type PreparedPart } from "./docs-markdown.ts";
import type { DocEntry } from "./docs-model.ts";
import type { DiagramProvider } from "@coding-adventures/mermaid-diagram-image";
import { createSiteDiagrams, diagramAssetRoutes } from "./diagrams.ts";
import type { ProductModel } from "./model.ts";
import { BASE, SITE_ORIGIN, attr, document, html } from "./site-shell.ts";

export interface DocsPage {
  /** Output route, e.g. `/products/cli-builder/docs/overview/index.html`. */
  readonly route: string;
  readonly html: string;
  readonly title: string;
  readonly description: string;
  readonly canonicalUrl: string;
}

/** The URL path (without `index.html`) of a product's docs home or one of its pages. */
export function docsHref(product: string, slug: string | null): string {
  return `${BASE}/products/${product}/docs/${slug === null ? "" : `${slug}/`}`;
}

/**
 * Routes of the diagram images the docs pages publish (MD05).  Rendering is the only
 * way to know them (a route is the hash of the drawn SVG), so this renders the docs
 * once; the build verifier and the route tests use it to state the expected route set.
 */
export function diagramRoutes(models: readonly ProductModel[], io: RepoIo): string[] {
  const diagrams = createSiteDiagrams(io);
  renderDocs(models, io, { routes: [], docs: [] }, "", diagrams);
  return diagramAssetRoutes(diagrams);
}

/** The route of a docs page, as the router/emitter names it. */
export function docsRoute(product: string, slug: string | null): string {
  return `/products/${product}/docs/${slug === null ? "" : `${slug}/`}index.html`;
}

/** What each product contributes to the "Built with Forme" inventory, without rendering anything. */
export function docsInventory(models: readonly ProductModel[]): SiteInventory["docs"] {
  return models.filter(m => m.docs.length > 0).map(m => ({
    product: m.slug,
    name: m.name,
    pages: m.docs.map(d => ({ slug: d.slug, title: d.title })),
  }));
}

/** Every route the docs sites of these products publish. */
export function docsRoutes(models: readonly ProductModel[]): string[] {
  return models.flatMap(m => m.docs.length === 0 ? [] : [docsRoute(m.slug, null), ...m.docs.map(d => docsRoute(m.slug, d.slug))]);
}

interface PreparedPage {
  readonly product: ProductModel;
  readonly entry: DocEntry;
  readonly parts: readonly PreparedPart[];
  readonly generated: GeneratedPage | null;
  readonly headings: readonly PageHeading[];
}

/**
 * Render the docs sites of every product that has a `docs` list.  `io` reads
 * the repository; `inventory` is what the generators may say about this site.
 */
export function renderDocs(models: readonly ProductModel[], io: RepoIo, inventory: SiteInventory, css: string, diagrams?: DiagramProvider): DocsPage[] {
  // Phase 1: prepare every page.
  const prepared = new Map<string, PreparedPage>();
  for (const product of models) {
    for (const entry of product.docs) {
      const used = new Set<string>();
      const parts: PreparedPart[] = [];
      let generated: GeneratedPage | null = null;
      const headings: PageHeading[] = [];
      if (entry.generated !== null) {
        const generator = GENERATORS[entry.generated];
        if (generator === undefined) throw new Error(`docs: ${product.slug}/${entry.slug} names unknown generator ${JSON.stringify(entry.generated)}`);
        generated = generator({ io, inventory });
        headings.push(...generated.headings);
      } else {
        for (const part of entry.parts) {
          let text: string;
          try { text = io.read(part.path); } catch { throw new Error(`docs: ${product.slug}/${entry.slug} names ${part.path}, which is not a tracked file`); }
          if (part.heading !== null) {
            const id = unique(slugify(part.heading), used);
            headings.push({ level: 2, id, text: part.heading });
            const prefixed = prepareBlocks(part, text, 3, used, id);
            parts.push(prefixed);
            headings.push(...prefixed.headings);
          } else {
            const plain = prepareBlocks(part, text, 2, used, null);
            parts.push(plain);
            headings.push(...plain.headings);
          }
        }
      }
      prepared.set(`${product.slug}/${entry.slug}`, { product, entry, parts, generated, headings });
    }
  }

  // Which docs page renders which repository file, and which anchors it has.
  const byPath = new Map<string, { href: string; ids: Set<string> }[]>();
  for (const page of prepared.values()) {
    for (const part of page.parts) {
      const list = byPath.get(part.part.path) ?? [];
      list.push({ href: docsHref(page.product.slug, page.entry.slug), ids: new Set(page.headings.map(h => h.id)) });
      byPath.set(part.part.path, list);
    }
  }

  // Phase 2: render.
  const pages: DocsPage[] = [];
  for (const product of models) {
    if (product.docs.length === 0) continue;
    pages.push(renderIndex(product, css));
    product.docs.forEach((entry, index) => {
      const page = prepared.get(`${product.slug}/${entry.slug}`)!;
      pages.push(renderPage(page, index, byPath, css, diagrams));
    });
  }
  return pages;
}

function unique(base: string, used: Set<string>): string {
  let id = base === "" ? "section" : base;
  for (let n = 1; used.has(id); n += 1) id = `${base}-${n}`;
  used.add(id);
  return id;
}

// ─── pages ──────────────────────────────────────────────────────────────

function sidebar(product: ProductModel, current: string | null): string {
  const item = (slug: string | null, label: string): string => {
    const here = slug === current;
    return `<li><a href="${docsHref(product.slug, slug)}"${here ? ' aria-current="page"' : ""}>${html(label)}</a></li>`;
  };
  return `<nav class="docs-nav" aria-label="${attr(product.name)} documentation">
    <p class="docs-nav-title"><a href="${BASE}/products/${attr(product.slug)}/">${html(product.name)}</a> docs</p>
    <ol>${item(null, "Documentation home")}${product.docs.map(d => item(d.slug, d.title)).join("")}</ol>
  </nav>`;
}

function renderIndex(product: ProductModel, css: string): DocsPage {
  const cards = product.docs.map(d => {
    const where = d.generated !== null
      ? "Generated from the repository when the site is built."
      : `Rendered from ${d.parts.map(p => `<code>${html(p.path)}</code>`).join(", ")}.`;
    return `<li><h2><a href="${docsHref(product.slug, d.slug)}">${html(d.title)}</a></h2>${d.description === null ? "" : `<p>${html(d.description)}</p>`}<p class="muted">${where}</p></li>`;
  }).join("");
  const first = product.docs[0]!;
  const body = `<div class="docs">${sidebar(product, null)}
  <main id="main"><article class="doc">
    <p class="crumb"><a href="${BASE}/products/">Products</a> / <a href="${BASE}/products/${attr(product.slug)}/">${html(product.name)}</a> / Docs</p>
    <h1>${html(product.name)} documentation</h1>
    <p class="lede">${html(product.pitch)}</p>
    <p>These pages are rendered by Forme from Markdown that lives in the repository, so they are as current as the files they come from. Each page says which file it renders and links to the full text on GitHub.</p>
    <ol class="doc-index">${cards}</ol>
    <nav class="pager" aria-label="Next page"><a class="next" rel="next" href="${docsHref(product.slug, first.slug)}"><span class="muted">Start with</span> ${html(first.title)}</a></nav>
  </article></main></div>`;
  const description = `${product.name} documentation: ${product.docs.map(d => d.title).join(", ")}.`;
  return {
    route: docsRoute(product.slug, null),
    html: document({ title: `${product.name} documentation · Coding Adventures products`, description, canonical: `${SITE_ORIGIN}${docsHref(product.slug, null)}`, css, body }),
    title: `${product.name} documentation`,
    description,
    canonicalUrl: `${SITE_ORIGIN}${docsHref(product.slug, null)}`,
  };
}

function renderPage(page: PreparedPage, index: number, byPath: LinkContext["pages"], css: string, diagrams: DiagramProvider | undefined): DocsPage {
  const { product, entry } = page;
  const toc = page.headings.filter(h => h.level <= 3);
  const tocHtml = toc.length < 2 ? "" : `<nav class="doc-toc" aria-label="On this page"><p class="doc-toc-title">On this page</p><ol>${toc.map(h =>
    `<li class="toc-${h.level}"><a href="#${attr(h.id)}">${html(h.text)}</a></li>`).join("")}</ol></nav>`;

  let content: string;
  if (page.generated !== null) {
    content = page.generated.html;
  } else {
    content = page.parts.map((part, partIndex) => {
      const context: LinkContext = { sourcePath: part.part.path, pages: byPath, diagrams, idPrefix: `p${partIndex}` };
      const lead = part.part.heading === null ? "" : (() => {
        const heading = page.headings.find(h => h.level === 2 && h.text === part.part.heading)!;
        return `<h2 id="${attr(heading.id)}">${html(heading.text)} <a class="anchor" href="#${attr(heading.id)}" aria-label="Link to this section">#</a></h2>`;
      })();
      const full = part.part.sections === null ? "Read the file on GitHub" : "Read the full file on GitHub";
      return `${lead}${renderBlocks(part.blocks as readonly BlockNode[], context)}<p class="doc-source">Rendered from <code>${html(part.part.path)}</code>${part.part.sections === null ? "" : ` (selected sections)`}. <a href="${attr(githubUrl(part.part.path))}">${full}</a>.</p>`;
    }).join("\n");
  }

  const prev = index === 0 ? null : product.docs[index - 1]!;
  const next = index === product.docs.length - 1 ? null : product.docs[index + 1]!;
  const pager = `<nav class="pager" aria-label="Previous and next pages">${
    prev === null ? `<a class="prev" rel="prev" href="${docsHref(product.slug, null)}"><span class="muted">Back to</span> Documentation home</a>` : `<a class="prev" rel="prev" href="${docsHref(product.slug, prev.slug)}"><span class="muted">Previous</span> ${html(prev.title)}</a>`
  }${
    next === null ? "" : `<a class="next" rel="next" href="${docsHref(product.slug, next.slug)}"><span class="muted">Next</span> ${html(next.title)}</a>`
  }</nav>`;

  const body = `<div class="docs">${sidebar(product, entry.slug)}
  <main id="main"><article class="doc">
    <p class="crumb"><a href="${BASE}/products/">Products</a> / <a href="${BASE}/products/${attr(product.slug)}/">${html(product.name)}</a> / <a href="${docsHref(product.slug, null)}">Docs</a></p>
    <h1>${html(entry.title)}</h1>
    ${entry.description === null ? "" : `<p class="lede">${html(entry.description)}</p>`}
    ${tocHtml}
    <div class="doc-body">
${content}
    </div>
    ${pager}
  </article></main></div>`;
  const description = entry.description ?? `${entry.title}: ${product.name} documentation.`;
  const canonicalUrl = `${SITE_ORIGIN}${docsHref(product.slug, entry.slug)}`;
  return {
    route: docsRoute(product.slug, entry.slug),
    html: document({ title: `${entry.title} · ${product.name} docs · Coding Adventures products`, description, canonical: canonicalUrl, css, body }),
    title: `${entry.title} · ${product.name} docs`,
    description,
    canonicalUrl,
  };
}
