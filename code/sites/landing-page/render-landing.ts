import { readFile } from "node:fs/promises";
import { resolve } from "node:path";
import {
  KERNEL_API_VERSION,
  Kinds,
  streamOf,
  type AssetRef,
  type ContentNode,
  type PageMeta,
  type RenderedPage,
} from "@coding-adventures/forme-types";
import { createOutputProvenance } from "@coding-adventures/forme-identity";
import { defineStage } from "@coding-adventures/forme-stage";
import { validateStyleDocument } from "@coding-adventures/forme-style-ir";
import { slicePerPage } from "@coding-adventures/forme-aot-css-slicer";
import { landingStyle } from "./landing-style.ts";
import { fillTokens, loadEvidence, type Evidence } from "./evidence.ts";
import {
  parseLandingModel,
  lineAnchor,
  type LandingDoor,
  type LandingLab,
  type LandingLine,
  type LandingLink,
  type LandingModel,
  type LandingPath,
  type LandingStat,
  type LandingWorkshopItem,
} from "./model.ts";

interface RenderLandingConfig {
  readonly cssPath: string;
  /** portfolio-stats.json, relative to the working directory. */
  readonly statsPath: string;
}

const renderLanding = defineStage({
  name: "@coding-adventures/site-landing-render",
  version: "0.1.0",
  apiVersion: KERNEL_API_VERSION,
  description: "Render the Coding Adventures landing model with Style IR and its web layout layer.",
  consumes: streamOf(Kinds.ContentNode),
  produces: streamOf(Kinds.RenderedPage),
  capabilities: ["storage:read"],
  configSchema: {
    type: "object",
    required: ["cssPath", "statsPath"],
    properties: { cssPath: { type: "string" }, statsPath: { type: "string" } },
  },
  async *run(rawInput, rawConfig, ctx) {
    const config = rawConfig as RenderLandingConfig;
    if (typeof config?.cssPath !== "string" || config.cssPath.length === 0) {
      throw new Error("site-landing-render: config.cssPath must be a non-empty string");
    }
    if (typeof config.statsPath !== "string" || config.statsPath.length === 0) {
      throw new Error("site-landing-render: config.statsPath must be a non-empty string");
    }
    // Read on every run: this stage is never skipped, so a refreshed stats
    // file always reaches the page even though the .landing source is unchanged.
    const evidence = await loadEvidence(config.statsPath);
    const layoutCss = await readFile(resolve(config.cssPath), "utf8");
    if (layoutCss.includes("</style")) {
      throw new Error("site-landing-render: layout CSS must not contain a closing style tag");
    }
    const validated = validateStyleDocument(landingStyle);
    if (validated.warnings.length !== 0) {
      throw new Error(`site-landing-render: Style IR warnings: ${validated.warnings.map(item => item.message).join("; ")}`);
    }
    const usedStyle = validated.document.rules.map(item => item.id);

    for await (const node of rawInput as AsyncIterable<ContentNode>) {
      ctx.cancellation.throwIfCancelled();
      if (node.route === null) {
        throw new Error(`site-landing-render: ${node.sourcePath} has no canonical route`);
      }
      const model = parseLandingModel(node.frontmatter.landing);
      const ogAsset = requireOgAsset(node.assetRefs, model.site.ogImage);
      const ogImage = assetPlaceholder(ogAsset);
      const styleArtifact = slicePerPage(
        validated.document,
        [{ id: node.route, usedRuleIds: usedStyle }],
        { activeContexts: [], scopePrefix: () => "" },
      ).artefacts.get(node.route);
      if (styleArtifact === undefined || styleArtifact.warnings.length !== 0) {
        throw new Error("site-landing-render: Style IR compilation failed");
      }
      const html = compactMarkup(
        renderDocument(model, ogImage, minifyCss(`${styleArtifact.css}\n${layoutCss}`), evidence),
      );
      const meta: PageMeta = {
        title: model.site.title,
        description: fillTokens(model.site.description, evidence.tokens),
        canonicalUrl: model.site.canonicalUrl,
        openGraph: {
          type: "website",
          title: model.site.title,
          description: model.site.shortDescription,
          url: model.site.canonicalUrl,
          image: ogImage,
        },
        structured: [],
        extra: { generator: "Forme" },
      };
      const page: RenderedPage = {
        route: node.route,
        html,
        usedStyle,
        usedIslands: [],
        usedAssets: [ogAsset.id],
        meta,
        provenance: createOutputProvenance([node]),
      };
      yield page as never;
    }
  },
});

/**
 * Lighthouse (and real first-time visitors) pay for every uncompressed byte of
 * this single-file page in TCP round trips: crossing roughly 43 KB costs a whole
 * extra round trip before first paint. The authored CSS is therefore shipped
 * minified: comments dropped, whitespace collapsed, quoted strings untouched.
 */
export function minifyCss(css: string): string {
  let out = "";
  let i = 0;
  while (i < css.length) {
    const ch = css[i] as string;
    if (ch === '"' || ch === "'") {
      let j = i + 1;
      while (j < css.length && css[j] !== ch) j += css[j] === "\\" ? 2 : 1;
      out += css.slice(i, j + 1);
      i = j + 1;
    } else if (ch === "/" && css[i + 1] === "*") {
      const end = css.indexOf("*/", i + 2);
      i = end === -1 ? css.length : end + 2;
    } else if (/\s/.test(ch)) {
      while (i < css.length && /\s/.test(css[i] as string)) i += 1;
      const prev = out.at(-1);
      const next = css[i];
      // Whitespace is only syntax between tokens that could otherwise fuse
      // (descendant selectors, `and (`, calc operators); drop it next to
      // punctuation that already separates tokens.
      if (prev !== undefined && next !== undefined && !"{};:,>".includes(prev) && !"{};,>".includes(next)) {
        out += " ";
      }
    } else if (ch === "0" && css[i + 1] === "." && /\d/.test(css[i + 2] ?? "") && !/[\w.-]/.test(out.at(-1) ?? " ")) {
      // `0.75rem` is `.75rem`: one byte per decimal. Only a bare number qualifies
      // (never `10.5`, `v0.5` or a name), and strings were copied verbatim above.
      i += 1;
    } else {
      out += ch;
      i += 1;
    }
  }
  return shortenCustomProperties(out.replaceAll(";}", "}"));
}

/**
 * Rename `--long-custom-property` names to `--a`, `--b`, ... by descending use
 * count. Every reference lives inside this one stylesheet (the markup carries no
 * inline styles), so the rename is lossless and the source keeps readable names.
 */
// A custom property starts a token: `--x` after `(`, `;`, `{`, `:` or space, never
// after a name character, so BEM class names like `.card--featured` are left alone.
const CUSTOM_PROPERTY = /(?<![\w-])--[\w-]+/g;

function shortenCustomProperties(css: string): string {
  const counts = new Map<string, number>();
  for (const [name] of css.matchAll(CUSTOM_PROPERTY)) counts.set(name, (counts.get(name) ?? 0) + 1);
  const ranked = [...counts].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1)).map(([name]) => name);
  const short = new Map(ranked.map((name, index) => [name, `--${shortName(index)}`]));
  return css.replace(CUSTOM_PROPERTY, name => short.get(name) as string);
}

function shortName(index: number): string {
  const letters = "abcdefghijklmnopqrstuvwxyz";
  return index < letters.length
    ? (letters[index] as string)
    : `${letters[Math.floor(index / letters.length) - 1]}${letters[index % letters.length]}`;
}

/** Strip HTML comments (to a fixed point) and the template's indentation; no <pre> exists on this page. */
export function compactMarkup(documentHtml: string): string {
  let out = documentHtml;
  let prev: string;
  do {
    prev = out;
    out = out.replace(/<!--[\s\S]*?-->\n?/g, "");
  } while (out !== prev);
  return out.replace(/\n[ \t]+/g, "\n");
}

function requireOgAsset(refs: readonly AssetRef[], sourcePath: string): AssetRef {
  const matches = refs.filter(ref => ref.role === "image" && ref.sourcePath === sourcePath);
  if (matches.length !== 1 || matches[0] === undefined) {
    throw new Error(`site-landing-render: expected one resolved OpenGraph asset for ${JSON.stringify(sourcePath)}`);
  }
  return matches[0];
}

function assetPlaceholder(ref: AssetRef): string {
  return `forme-asset:${encodeURIComponent(ref.id)}${ref.urlSuffix ?? ""}`;
}

function renderDocument(model: LandingModel, ogImage: string, css: string, evidence: Evidence): string {
  const site = model.site;
  const description = fillTokens(site.description, evidence.tokens);
  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <meta name="color-scheme" content="light dark">
  <meta name="theme-color" content="#f3efe5" media="(prefers-color-scheme: light)">
  <meta name="theme-color" content="#101b18" media="(prefers-color-scheme: dark)">
  <link rel="icon" href="${FAVICON_HREF}">
  <meta name="description" content="${attr(description)}">
  <link rel="canonical" href="${attr(site.canonicalUrl)}">
  <meta property="og:type" content="website">
  <meta property="og:title" content="${attr(site.title)}">
  <meta property="og:description" content="${attr(site.shortDescription)}">
  <meta property="og:url" content="${attr(site.canonicalUrl)}">
  <meta property="og:image" content="${attr(ogImage)}">
  <meta property="og:image:width" content="${site.ogImageWidth}">
  <meta property="og:image:height" content="${site.ogImageHeight}">
  <meta property="og:image:alt" content="Coding Adventures — A software factory run by AI agents.">
  <meta name="twitter:card" content="summary_large_image">
  <meta name="twitter:image" content="${attr(ogImage)}">
  <meta name="generator" content="Forme">
  <title>${html(site.title)}</title>
  <style>
${css}
  </style>
</head>
<body>
  <!-- Generated by Forme. Edit data/index.landing, landing-style.ts, or landing.css. -->
  <a class="skip-link" href="#main">Skip to content</a>
  ${renderHeader(model)}
  <main id="main">
    ${renderHero(model, evidence)}
    ${renderEvidence(model, evidence)}
    ${renderDoors(model.doors)}
    ${renderLines(model)}
    ${renderDemos(model)}
    ${renderWayback(model)}
    ${renderPaths(model.paths)}
    ${renderLabs(model.labs)}
    ${renderForme(model)}
    ${renderWorkshop(model.workshop)}
  </main>
  <footer class="site-footer">
    <div class="shell footer-grid">
      <p class="footer-line">${html(model.footer)}</p>
      <div class="footer-meta"><div>Generated by Forme</div><div>Updated ${html(evidence.date)}</div></div>
    </div>
  </footer>
</body>
</html>
`;
}

/**
 * The favicon: the header's "CA" mark (a dark disc with light monospace
 * letters) as an inline SVG data: URI, so it costs no request and no asset.
 * Only `#`, `<` and `>` are percent-encoded, which keeps it small and safe for
 * naive HTML scanners.
 */
const FAVICON_SVG = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9'><circle cx='4.5' cy='4.5' r='4.5' fill='%2315231f'/><text x='4.5' y='6' font-family='monospace' font-size='4' font-weight='700' text-anchor='middle' fill='%23f8f4e9'>CA</text></svg>";
const FAVICON_HREF = `data:image/svg+xml,${FAVICON_SVG.replaceAll("<", "%3C").replaceAll(">", "%3E")}`;

/**
 * The primary navigation links.  The brand mark already links home, so the
 * list starts with the other pages and the sections further down this one.
 */
function navLinks(model: LandingModel): string {
  return `<a href="/coding-adventures/products/">Products</a><a href="/coding-adventures/factory/">How it's built</a>
        <a href="#paths">Learning paths</a><a href="#labs">Live labs</a><a href="#forme">Forme</a>
        <a class="github-link" href="${attr(model.site.repositoryUrl)}">View source <span aria-hidden="true">↗</span></a>`;
}

/**
 * Below 1180px a CSS-only `<details>` disclosure holds the links, so a phone
 * visitor can reach every one of them without script; from 1180px the same
 * links sit inline.  Exactly one of the two navs is displayed at any width.
 */
function renderHeader(model: LandingModel): string {
  const links = navLinks(model);
  return `<header class="site-header">
    <div class="shell masthead">
      <a class="brand" href="/coding-adventures/" aria-label="Coding Adventures home">
        <span class="brand-mark" aria-hidden="true">CA</span>
        <span class="brand-copy"><span class="brand-name">coding-adventures</span><span class="brand-note">An inspectable computing lab</span></span>
      </a>
      <nav class="site-nav nav-wide" aria-label="Primary navigation">
        ${links}
      </nav>
      <details class="nav-menu"><summary>Menu</summary>
      <nav class="site-nav nav-pop" aria-label="Menu">
        ${links}
      </nav></details>
    </div>
  </header>`;
}

function renderHero(model: LandingModel, evidence: Evidence): string {
  const hero = model.hero;
  return `<section class="hero"><div class="shell hero-grid"><div>
      <p class="eyebrow">${html(hero.eyebrow)}</p>
      <h1>${html(hero.title)}<em>${html(hero.accent)}</em></h1>
      <p class="hero-intro">${html(fillTokens(hero.intro, evidence.tokens))}</p>
      <div class="hero-actions">${button(hero.primaryAction, "button-primary", " →")}${button(hero.secondaryAction, "button-secondary")}</div>
    </div><aside class="stack-map" aria-label="The layers of the stack">
      <div class="map-head"><span>Layers of the stack</span><span>Bottom to top</span></div>
      <ol class="stack-list">${hero.stack.map(item => `<li><span>${html(item.label)}</span><small>${html(item.detail)}</small></li>`).join("")}</ol>
    </aside></div></section>`;
}

/**
 * The evidence strip: six generated numbers and the commit they were counted
 * at. The values come from `evidence`, which is built from portfolio-stats.json,
 * so this function never formats a literal figure.
 */
function renderEvidence(model: LandingModel, evidence: Evidence): string {
  return `<section class="evidence" id="evidence" aria-labelledby="evidence-title"><div class="shell">
    <h2 id="evidence-title" class="eyebrow">${html(model.evidence.title)}</h2>
    <ul class="evidence-grid">${evidence.items.map(item => `<li class="stat">${stat(item)}</li>`).join("")}</ul>
    <p class="evidence-note"><span>As of <code>${html(evidence.sha)}</code>, <time datetime="${attr(evidence.date)}">${html(evidence.date)}</time></span><span>${html(model.evidence.note)}</span></p>
  </div></section>`;
}

/** The three doors: Products, How it's built, Learn. Each card is one link. */
function renderDoors(doors: readonly LandingDoor[]): string {
  return `<section class="doors" id="doors" aria-labelledby="doors-title"><div class="shell">
    <h2 id="doors-title" class="eyebrow">Three ways in</h2>
    <div class="door-grid">${doors.map(door => `<a class="door" href="${attr(door.href)}"><span class="door-number">${html(door.number)}</span><h3>${html(door.title)}</h3><p>${html(door.description)}</p><ul>${door.points.map(point => `<li>${html(point)}</li>`).join("")}</ul><span class="door-cta">${html(door.cta)} <span aria-hidden="true">→</span></span></a>`).join("")}</div>
  </div></section>`;
}

/** Seven compact cards, one per product line, each linking to its section on /products/. */
function renderLines(model: LandingModel): string {
  const lines = model.lines;
  return `<section class="section lines" id="lines" aria-labelledby="lines-title"><div class="shell">
    <div class="section-head"><div><p class="eyebrow">Product lines</p><h2 id="lines-title">${html(lines.title)}</h2></div>
      <p class="section-lede">${html(lines.lede)}</p></div>
    <div class="line-grid">${lines.items.map(renderLine).join("")}</div>
  </div></section>`;
}

function renderLine(line: LandingLine): string {
  return `<a class="line-card" href="/coding-adventures/products/#${attr(lineAnchor(line.name))}"><h3>${html(line.name)}</h3><p>${html(line.description)}</p><ul class="flagships">${line.flagships.map(name => `<li>${html(name)}</li>`).join("")}</ul></a>`;
}

function renderDemos(model: LandingModel): string {
  const demos = model.demos;
  return `<section class="section demos" id="demos" aria-labelledby="demos-title"><div class="shell">
    <div class="section-head"><div><p class="eyebrow">Featured demos</p><h2 id="demos-title">${html(demos.title)}</h2></div>
      <p class="section-lede">${html(demos.lede)}</p></div>
    <div class="demo-grid">${demos.items.map(item => `<a class="demo-card" href="${attr(item.href)}"><div class="card-top"><span>${html(item.kicker)}</span></div><h3>${html(item.title)}</h3><p>${html(item.description)}</p></a>`).join("")}</div>
  </div></section>`;
}

/**
 * The wayback machine: six featured historical rebuilds in the same card
 * style as the demos, then a link to the full collection and a one-line nod
 * to the CPU zoo and historical languages that have no card of their own.
 */
function renderWayback(model: LandingModel): string {
  const wayback = model.wayback;
  return `<section class="section wayback" id="wayback" aria-labelledby="wayback-title"><div class="shell">
    <div class="section-head"><div><p class="eyebrow">Wayback machine</p><h2 id="wayback-title">${html(wayback.title)}</h2></div>
      <p class="section-lede">${html(wayback.lede)}</p></div>
    <div class="demo-grid">${wayback.items.map(item => `<a class="demo-card" href="${attr(item.href)}"><div class="card-top"><span>${html(item.kicker)}</span></div><h3>${html(item.title)}</h3><p>${html(item.description)}</p></a>`).join("")}</div>
    <p class="wayback-more">${html(wayback.more)} <a class="wayback-link" href="${attr(wayback.collection.href)}">${html(wayback.collection.label)} <span aria-hidden="true">→</span></a></p>
  </div></section>`;
}

function renderPaths(paths: readonly LandingPath[]): string {
  return `<section class="section trails" id="paths"><div class="shell">
    <div class="section-head"><div><p class="eyebrow">Ways to explore</p><h2>Pick a thread.<br>Follow it end to end.</h2></div>
      <p class="section-lede">Explore computing through specifications, teaching material, reusable packages, and runnable experiments. Learn human languages through cumulative books and practice.</p></div>
    <div class="trail-grid">${paths.map(path => `<article class="trail-card"><span class="trail-number">${html(path.number)}</span><h3>${html(path.title)}</h3><p>${html(path.description)}</p><div class="trail-links">${path.links.map(link).join("")}</div></article>`).join("")}</div>
  </div></section>`;
}

function renderLabs(labs: readonly LandingLab[]): string {
  return `<section class="section labs" id="labs"><div class="shell">
    <div class="section-head"><div><p class="eyebrow">Live from the repository</p><h2>Open the machinery.</h2></div>
      <p class="section-lede">Open browser experiments, applications, documentation, and generated books. The interactive labs let you change inputs and inspect intermediate state.</p></div>
    <div class="lab-grid">${labs.map(lab => `<a class="lab-card${lab.featured ? " featured" : ""}" href="${attr(lab.href)}"><div class="card-top"><span>${html(lab.kicker)}</span></div><h3>${html(lab.title)}</h3><p>${html(lab.description)}</p><div class="tag-row">${lab.tags.map(tag => `<span class="tag">${html(tag)}</span>`).join("")}</div></a>`).join("")}</div>
  </div></section>`;
}

function renderForme(model: LandingModel): string {
  const forme = model.forme;
  return `<section class="forme" id="forme"><div class="shell forme-layout"><div>
    <p class="eyebrow">${html(forme.eyebrow)}</p><h2>${html(forme.title)}</h2><p class="forme-copy">${html(forme.description)}</p>
    <div class="forme-actions">${forme.actions.map((action, index) => button(action, index === 0 ? "button-primary" : "button-secondary")).join("")}</div>
  </div><div><ol class="pipeline">${forme.pipeline.map(item => `<li><strong>${html(item.label)}</strong><span>${html(item.detail)}</span></li>`).join("")}</ol>
    <div class="forme-status">${forme.status.map(item => `<div class="status-cell"><strong>${html(item.value)}</strong><span>${html(item.label)}</span></div>`).join("")}</div>
  </div></div></section>`;
}

function renderWorkshop(items: readonly LandingWorkshopItem[]): string {
  return `<section class="section workshop"><div class="shell">
    <div class="section-head"><div><p class="eyebrow">Explore the source</p><h2>What the lab is building now.</h2></div><p class="section-lede">Follow these links into the repository's source and design records. Each track keeps its own implementation status and acceptance evidence.</p></div>
    <div class="workshop-grid">${items.map(item => `<article class="workshop-item"><span>${html(item.kicker)}</span><h3><a href="${attr(item.href)}">${html(item.title)}</a></h3><p>${html(item.description)}</p></article>`).join("")}</div>
  </div></section>`;
}

function button(action: LandingLink, className: string, suffix = ""): string {
  return `<a class="button ${className}" href="${attr(action.href)}">${html(action.label)}${suffix}</a>`;
}

function link(item: LandingLink): string {
  return `<a href="${attr(item.href)}">${html(item.label)}</a>`;
}

function stat(item: LandingStat): string {
  return `<strong>${html(item.value)}</strong><span>${html(item.label)}</span>`;
}

function html(value: string): string {
  return value.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
}

function attr(value: string): string {
  return html(value).replaceAll('"', "&quot;").replaceAll("'", "&#39;");
}

export default renderLanding;
export { renderLanding, renderDocument };
