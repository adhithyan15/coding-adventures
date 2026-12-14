/**
 * render-wayback.ts — the wayback collection model (wayback-model.ts) → one
 * static HTML page at `/products/wayback/`.
 *
 * Page anatomy:
 *
 *   header     the title, the owner's framing sentence and a section list
 *   intro      how to read the cards (the status words)
 *   sections   five labelled regions, each a grid of entry cards
 *
 * One entry card says, in order: the name and, only when a repository file
 * states it, the original year; the status badge; one line on what was
 * rebuilt and the constraint it shows; a demo button when a live page exists;
 * links to the spec and the product page; and the source paths.
 *
 * Accessibility.  Every region is a labelled landmark; the status is spelled
 * out in text (colour only reinforces it); each era of the gate-level zoo and a card's source list sit in a
 * native `<details>` when it has more than two paths, so there is no script;
 * a section with a `subpage` (the gate-level zoo) keeps only a compact index of names here and
 * its cards on their own page, because page bytes drive Lighthouse's score;
 * the grid collapses to one column at phone width.
 *
 * Rendering is a pure function of the model, so the output is deterministic.
 */

import { BASE, REPO_URL, SITE_ORIGIN, attr, document, html, statusGlyph } from "./site-shell.ts";
import type { WaybackCollection, WaybackEntry, WaybackSection } from "./wayback-model.ts";
import { WAYBACK_ROUTE, waybackEntries } from "./wayback-model.ts";

export function renderWayback(collection: WaybackCollection, css: string): string {
  const total = waybackEntries(collection).length;
  const toc = `<nav class="toc" aria-label="On this page"><ol>${collection.sections.map(s =>
    `<li><a href="#${attr(s.id)}">${html(s.title)}</a></li>`).join("")}</ol></nav>`;
  const intro = collection.intro.map(p => `<p>${html(p)}</p>`).join("");
  const main = `<main id="main">
    <article class="wayback">
    <header class="page-head"><p class="crumb"><a href="${BASE}/products/">Products</a> / Wayback machine</p>
    <h1>${html(collection.title)}</h1>
    <p class="lede">${html(collection.lede)}</p>${toc}</header>
    <section id="how-to-read" aria-labelledby="how-to-read-title"><h2 id="how-to-read-title">How to read this page</h2>${intro}
    <p class="muted">${total} entries in ${collection.sections.length} sections.</p></section>
    ${collection.sections.map(renderSection).join("\n    ")}
    </article>
  </main>`;
  return document({
    title: `${collection.title} · Coding Adventures`,
    description: collection.description,
    canonical: `${SITE_ORIGIN}${BASE}/${collection.route}/`,
    css,
    body: main,
  });
}

function renderSection(section: WaybackSection): string {
  const count = section.groups.reduce((n, g) => n + g.entries.length, 0);
  const lead = `<p>${html(section.intro)} <span class="muted">(${count} ${count === 1 ? "entry" : "entries"})</span></p>`;
  if (section.subpage !== null) {
    // The cards are on their own page; this page keeps a compact index of names.
    const target = `${BASE}/${WAYBACK_ROUTE}/${section.subpage}/`;
    // One link per group (era) and the entry names as plain text: a link per
    // entry would repeat the long URL 44 times and cost more first-paint time
    // than the page can spare.  Every name stays findable on this page, and each
    // card keeps its own `#id` on the subpage.
    const groups = section.groups.map(group => {
      const heading = group.title === null ? "" : `<h3><a href="${target}#${eraId(group.title)}">${html(group.title)}</a> <span class="muted">(${group.entries.length})</span></h3>`;
      return `${heading}<p class="names">${group.entries.map(entry => html(entry.name)).join(", ")}</p>`;
    }).join("");
    return `<section id="${attr(section.id)}" aria-labelledby="${attr(section.id)}-title"><h2 id="${attr(section.id)}-title">${html(section.title)}</h2>
    ${lead}<p><a class="button" href="${target}">Open the full ${html(section.title)} page</a></p>${groups}</section>`;
  }
  return `<section id="${attr(section.id)}" aria-labelledby="${attr(section.id)}-title"><h2 id="${attr(section.id)}-title">${html(section.title)}</h2>
    ${lead}${cardGroups(section, 3)}</section>`;
}

/**
 * The groups of a section as card lists.  `top` is the heading level directly
 * below the section's own heading: a titled group (an era) gets that level and
 * its cards the next one; an untitled group's cards take it themselves.
 */
function cardGroups(section: WaybackSection, top: 2 | 3): string {
  return section.groups.map(group => {
    const level = (group.title === null ? top : top + 1) as 2 | 3 | 4;
    const heading = group.title === null ? "" : `<h${top} id="${eraId(group.title)}">${html(group.title)}</h${top}>`;
    return `${heading}<ul class="cards">${group.entries.map(entry => card(entry, level)).join("")}</ul>`;
  }).join("");
}

/** Anchor of a group heading (an era): the title lower-cased, runs of other characters becoming one dash. */
function eraId(title: string): string {
  return `era-${title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "")}`;
}

/**
 * The page for a section that has its own `subpage`: every card, with the
 * section's id and markup unchanged so the same anchors and selectors work.
 */
export function renderWaybackSubpage(collection: WaybackCollection, section: WaybackSection, css: string): string {
  const count = section.groups.reduce((n, g) => n + g.entries.length, 0);
  const main = `<main id="main">
    <article class="wayback">
    <header class="page-head"><p class="crumb"><a href="${BASE}/products/">Products</a> / <a href="${BASE}/${WAYBACK_ROUTE}/">${html(collection.title)}</a> / ${html(section.title)}</p>
    <h1>${html(section.title)}</h1>
    <p class="lede">${html(section.intro)} <span class="muted">(${count} entries)</span></p></header>
    <section id="${attr(section.id)}" aria-label="${attr(section.title)}">${cardGroups(section, 2)}</section>
    </article>
  </main>`;
  return document({
    title: `${section.title} · ${collection.title} · Coding Adventures`,
    description: section.intro,
    canonical: `${SITE_ORIGIN}${BASE}/${WAYBACK_ROUTE}/${section.subpage}/`,
    css,
    body: main,
  });
}

/**
 * One entry card, written compactly on purpose.  Lighthouse's simulated
 * network makes the document's byte count the biggest lever on this long page's
 * performance score (about 5 ms per KB), so a card carries no wrapper lists, no
 * per-path `<code>` tags and no repeated class names that CSS can express
 * with a selector: status and year share one line, links are plain anchors in a
 * paragraph (CSS puts each on its own line and sets them in a monospace face).
 */
function card(entry: WaybackEntry, level: 2 | 3 | 4): string {
  const h = `h${level}`;
  const year = entry.year === null ? "" : ` <span class="sr-only">Original year: </span>${html(entry.year)}`;
  const demo = entry.demo === null ? "" : `<p><a class="button" href="${attr(BASE + entry.demo.href)}">${html(entry.demo.label)}</a></p>`;
  const note = entry.note === null ? "" : `<p class="muted">${html(entry.note)}</p>`;
  const links = [
    entry.spec === null ? "" : `<p class="links">Spec: ${pathLink(entry.spec)}</p>`,
    entry.product === null ? "" : `<p class="links">Product page: <a href="${BASE}/products/${attr(entry.product)}/">${html(entry.product)}</a></p>`,
  ].join("");
  return `<li class="card" id="${attr(entry.id)}"><${h}>${html(entry.name)}</${h}><p class="meta"><span class="badge status-${entry.status.toLowerCase()}">${statusGlyph(entry.status)}<span class="sr-only">Status: </span>${html(entry.status)}</span>${year}</p>
<p>${html(entry.what)}</p>${demo}${note}${links}${sources(entry.sources)}</li>`;
}

/** One or two paths are shown inline; more go in a native disclosure so cards stay short. */
function sources(paths: readonly string[]): string {
  const list = paths.map(pathLink).join("");
  return paths.length <= 2
    ? `<p class="links sources">${list}</p>`
    : `<details class="sources"><summary>Source (${paths.length} paths)</summary><p class="links">${list}</p></details>`;
}

/**
 * What a path link says.  The full path is in the href (and a keyboard user
 * sees it in the status bar); the text keeps what identifies the thing, which
 * is the file name for a file and `<lane>/<package>` for a directory, so a card
 * does not print every path twice.
 */
function pathLabel(path: string, kind: "blob" | "tree"): string {
  const parts = path.split("/");
  return kind === "blob" ? parts[parts.length - 1]! : parts.slice(-2).join("/");
}

/** Files have an extension in their last segment; directories do not. */
function pathLink(path: string): string {
  const kind = /\.[A-Za-z0-9]+$/.test(path) ? "blob" as const : "tree" as const;
  return `<a href="${REPO_URL}/${kind}/main/${attr(path)}">${html(pathLabel(path, kind))}</a>`;
}
