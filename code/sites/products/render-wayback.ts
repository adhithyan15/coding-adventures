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
 * out in text (colour only reinforces it); a card's source list sits in a
 * native `<details>` when it has more than two paths, so there is no script;
 * the grid collapses to one column at phone width.
 *
 * Rendering is a pure function of the model, so the output is deterministic.
 */

import { BASE, REPO_URL, SITE_ORIGIN, attr, document, html } from "./site-shell.ts";
import type { WaybackCollection, WaybackEntry, WaybackSection } from "./wayback-model.ts";
import { waybackEntries } from "./wayback-model.ts";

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
  const groups = section.groups.map(group => {
    const level = group.title === null ? 3 : 4;
    const heading = group.title === null ? "" : `<h3>${html(group.title)}</h3>`;
    return `${heading}<ul class="cards">${group.entries.map(entry => card(entry, level)).join("")}</ul>`;
  }).join("");
  return `<section id="${attr(section.id)}" aria-labelledby="${attr(section.id)}-title"><h2 id="${attr(section.id)}-title">${html(section.title)}</h2>
    <p>${html(section.intro)} <span class="muted">(${count} ${count === 1 ? "entry" : "entries"})</span></p>${groups}</section>`;
}

function card(entry: WaybackEntry, level: 3 | 4): string {
  const h = `h${level}`;
  const year = entry.year === null ? "" : `<p class="meta"><span class="sr-only">Original year: </span>${html(entry.year)}</p>`;
  const demo = entry.demo === null ? "" : `<p><a class="button" href="${attr(BASE + entry.demo.href)}">${html(entry.demo.label)}</a></p>`;
  const note = entry.note === null ? "" : `<p class="muted">${html(entry.note)}</p>`;
  const links = [
    entry.spec === null ? "" : `<li>Spec: ${pathLink(entry.spec)}</li>`,
    entry.product === null ? "" : `<li>Product page: <a href="${BASE}/products/${attr(entry.product)}/">${html(entry.product)}</a></li>`,
  ].join("");
  return `<li class="card" id="${attr(entry.id)}"><${h}>${html(entry.name)}</${h}>${year}
    <ul class="badges" aria-label="Status"><li class="badge status status-${entry.status.toLowerCase()}"><span class="sr-only">Status: </span>${html(entry.status)}</li></ul>
    <p>${html(entry.what)}</p>${demo}${note}${links === "" ? "" : `<ul class="links">${links}</ul>`}${sources(entry.sources)}</li>`;
}

/** One or two paths are shown inline; more go in a native disclosure so cards stay short. */
function sources(paths: readonly string[]): string {
  const list = `<ul class="paths">${paths.map(p => `<li>${pathLink(p)}</li>`).join("")}</ul>`;
  return paths.length <= 2
    ? `<div class="sources"><p class="muted">Source</p>${list}</div>`
    : `<details class="sources"><summary>Source (${paths.length} paths)</summary>${list}</details>`;
}

/** Files have an extension in their last segment; directories do not. */
function pathLink(path: string): string {
  const kind = /\.[A-Za-z0-9]+$/.test(path) ? "blob" : "tree";
  return `<a href="${REPO_URL}/${kind}/main/${attr(path)}"><code>${html(path)}</code></a>`;
}
