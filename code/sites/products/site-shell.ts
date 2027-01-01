/**
 * site-shell.ts — what every page of the site shares: URL constants, HTML
 * escaping, and the document frame (head, skip link, navigation, footer).
 *
 * Output is plain semantic HTML plus one inline stylesheet: no scripts, no
 * inline event handlers, no remote resources, so it works under a strict
 * Content-Security-Policy and with JavaScript disabled.
 */

export const SITE_ORIGIN = "https://adhithyan15.github.io";
export const BASE = "/coding-adventures";
export const REPO_URL = "https://github.com/adhithyan15/coding-adventures";
/** The "Built with Forme" link target: the post that explains the pipeline. */
export const FORME_LINK = `${BASE}/blog/2026-05-12-why-forme.html`;

/**
 * Split a stylesheet into its top-level blocks: `prelude { body }` for rules and
 * at-rules, or a bare statement ending in `;` (such as `@import`).  Braces only
 * occur as block delimiters in products.css (no strings or urls carry one).
 */
function cssBlocks(css: string): { prelude: string; body: string | null }[] {
  const blocks: { prelude: string; body: string | null }[] = [];
  let i = 0;
  while (i < css.length) {
    let j = i;
    while (j < css.length && css[j] !== "{" && css[j] !== ";") j += 1;
    if (j >= css.length) break;
    const prelude = css.slice(i, j).trim();
    if (css[j] === ";") {
      blocks.push({ prelude, body: null });
      i = j + 1;
      continue;
    }
    let depth = 1;
    let k = j + 1;
    while (k < css.length && depth > 0) {
      if (css[k] === "{") depth += 1;
      else if (css[k] === "}") depth -= 1;
      k += 1;
    }
    blocks.push({ prelude, body: css.slice(j + 1, k - 1) });
    i = k;
  }
  return blocks;
}

/**
 * Keep only the rules a page can match.  A rule survives when at least one
 * selector in its list names classes that all occur in the page's HTML (or
 * names no class at all, such as `body` or `:root`).  At-rules with a block
 * (`@media`) are sliced recursively and dropped when nothing is left.  This is
 * the same idea as Forme's per-page CSS slicing (FM06), applied to the one
 * hand-written stylesheet: a docs page does not ship the wayback card rules.
 */
export function sliceCss(css: string, usedClasses: ReadonlySet<string>): string {
  const keep = (selector: string): boolean => {
    const classes = [...selector.matchAll(/\.(-?[_a-zA-Z][\w-]*)/g)].map(m => m[1]!);
    return classes.every(name => usedClasses.has(name));
  };
  const out: string[] = [];
  for (const block of cssBlocks(css)) {
    if (block.body === null) { out.push(`${block.prelude};`); continue; }
    if (block.prelude.startsWith("@media") || block.prelude.startsWith("@supports")) {
      const inner = sliceCss(block.body, usedClasses);
      if (inner !== "") out.push(`${block.prelude}{${inner}}`);
    } else if (block.prelude.startsWith("@")) {
      out.push(`${block.prelude}{${block.body}}`);
    } else if (block.prelude.split(",").some(keep)) {
      out.push(`${block.prelude}{${block.body}}`);
    }
  }
  return out.join("\n");
}

/** Classes the shell itself uses (outside the page body). */
const SHELL_CLASSES = ["shell", "skip-link", "site-header", "brand", "site-footer", "nav-inline", "nav-menu", "nav-panel"];

/** Every class name that appears in a `class="..."` attribute of the page body. */
function usedClasses(body: string): Set<string> {
  const used = new Set<string>(SHELL_CLASSES);
  for (const match of body.matchAll(/class="([^"]*)"/g)) {
    for (const name of match[1]!.split(/\s+/)) if (name !== "") used.add(name);
  }
  return used;
}

/**
 * Strip comments and layout whitespace from the stylesheet before it is
 * inlined, after slicing it to the rules the page can match.  The CSS is
 * repeated in every page, and Lighthouse's simulated network makes every
 * kilobyte of a page cost several milliseconds of first paint, so the readable
 * source in `products.css` is shipped sliced and minified.  Only whitespace is
 * touched (no property or selector is rewritten); the one string in the
 * stylesheet (an arrow in `content`) has no whitespace, so the transform cannot
 * change meaning.
 */
export function minifyCss(css: string): string {
  return css
    .replace(/\/\*[\s\S]*?\*\//g, "")
    .replace(/\s+/g, " ")
    .replace(/ ?([{};,]) ?/g, "$1")
    .replace(/: /g, ":")
    .replace(/;}/g, "}")
    .trim();
}

/**
 * `social: false` leaves out the Open Graph tags.  The 2,000 generated package pages use it:
 * the tags repeat the title, description and URL (about 450 bytes a page), and Forme's
 * emitter caps a site's page content at 32 MiB.
 */
export function document(page: { title: string; description: string; canonical: string; css: string; body: string; social?: boolean }): string {
  return `<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <meta name="viewport" content="width=device-width, initial-scale=1.0">
  <meta name="color-scheme" content="light dark">
  <meta name="theme-color" content="#fbfaf6" media="(prefers-color-scheme: light)">
  <meta name="theme-color" content="#101816" media="(prefers-color-scheme: dark)">
  <link rel="icon" href="${FAVICON_HREF}">
  <meta name="description" content="${attr(page.description)}">
  <link rel="canonical" href="${attr(page.canonical)}">
${page.social === false ? "" : `  <meta property="og:type" content="website">
  <meta property="og:title" content="${attr(page.title)}">
  <meta property="og:description" content="${attr(page.description)}">
  <meta property="og:url" content="${attr(page.canonical)}">
`}  <meta name="generator" content="Forme">
  <title>${html(page.title)}</title>
  <style>
${minifyCss(sliceCss(page.css.replace(/\/\*[\s\S]*?\*\//g, ""), usedClasses(page.body)))}
  </style>
</head>
<body>
  <!-- Generated by Forme. Edit data/*.product, data/pages/*.page or products.css, not this file. -->
  <a class="skip-link" href="#main">Skip to content</a>
  ${siteHeader(page.canonical)}
  <div class="shell">
  ${page.body}
  </div>
  <footer class="site-footer"><div class="shell"><p>Built with <a href="${FORME_LINK}">Forme</a>, the repository's own static-site pipeline. <a href="${BASE}/products/build-report/">Build report</a>. <a href="${BASE}/products/wayback/">Wayback machine</a>. <a href="${BASE}/factory/">How it's built</a>. <a href="${BASE}/about/">About</a>.</p></div></footer>
</body>
</html>
`;
}

/**
 * The favicon: the landing header's "CA" mark (a dark disc with light
 * monospace letters) as an inline SVG data: URI, so no request is made and no
 * file has to be fingerprinted.  Only `#`, `<` and `>` are percent-encoded (`#` would start a
 * fragment; the angle brackets would confuse naive HTML scanners); the SVG uses single quotes, so the value sits safely inside a
 * double-quoted attribute and stays small (the now-building page has a byte budget).
 */
const FAVICON_SVG = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 64 64'><circle cx='32' cy='32' r='32' fill='%2315231f'/><text x='32' y='42' font-family='monospace' font-size='28' font-weight='800' text-anchor='middle' fill='%23f8f4e9'>CA</text></svg>";
export const FAVICON_HREF = `data:image/svg+xml,${FAVICON_SVG.replaceAll("<", "%3C").replaceAll(">", "%3E")}`;

/** The primary navigation: label, URL and the route prefix that makes it the current section. */
const NAV_ITEMS: readonly { label: string; href: string; section: string | null }[] = [
  { label: "Products", href: `${BASE}/products/`, section: `${BASE}/products` },
  { label: "How it's built", href: `${BASE}/factory/`, section: `${BASE}/factory` },
  { label: "About", href: `${BASE}/about/`, section: `${BASE}/about` },
  { label: "Blog", href: `${BASE}/blog/index.html`, section: null },
  { label: "Source", href: REPO_URL, section: null },
];

/** True when `path` is the section root or lies below it (`/x` matches `/x` and `/x/y`, not `/xy`). */
function inSection(path: string, section: string): boolean {
  return path === section || path.startsWith(`${section}/`);
}

/** Extract the site-relative pathname when `canonical` shares `SITE_ORIGIN`. */
function sitePath(canonical: string): string {
  try {
    const parsed = new URL(canonical);
    return parsed.origin === SITE_ORIGIN ? parsed.pathname : "";
  } catch {
    return "";
  }
}

/** The links of the primary navigation; the one for the page's own section carries `aria-current="page"`. */
export function navLinks(canonical: string): string {
  const path = sitePath(canonical);
  return NAV_ITEMS.map(item => `<a href="${attr(item.href)}"${item.section !== null && inSection(path, item.section) ? ' aria-current="page"' : ""}>${html(item.label)}</a>`).join("");
}

/**
 * The header.  Below 48rem a CSS-only `<details>` disclosure holds the links
 * (no script, keyboard and touch work natively); from 48rem up the same links
 * are laid out inline.  Exactly one of the two navs is displayed at any width.
 */
function siteHeader(canonical: string): string {
  const links = navLinks(canonical);
  return `<header class="site-header"><div class="shell">
    <a class="brand" href="${BASE}/">coding-adventures</a>
    <nav class="nav-inline" aria-label="Primary navigation">${links}</nav>
    <details class="nav-menu"><summary>Menu</summary><nav class="nav-panel" aria-label="Primary navigation">${links}</nav></details>
  </div></header>`;
}

/** The status symbols; a distinct shape per status so the state never relies on colour alone (WCAG 1.4.1). */
export const STATUS_GLYPHS: Readonly<Record<string, string>> = { Live: "●", Ready: "✓", Prototype: "▲", Research: "◇", Spec: "□" };

/** The decorative glyph for a status; the status word beside it carries the meaning. */
export function statusGlyph(status: string): string {
  return `<span class="status-glyph" aria-hidden="true">${Object.hasOwn(STATUS_GLYPHS, status) ? STATUS_GLYPHS[status] : "·"}</span>`;
}

export function html(value: string): string {
  return value.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
}

export function attr(value: string): string {
  return html(value).replaceAll('"', "&quot;").replaceAll("'", "&#39;");
}

/**
 * The opening `<pre>` tag for every code block on the site.
 *
 * `products.css` lets `pre` scroll sideways (`overflow-x: auto`) so a long
 * command never widens the page on a phone.  A scrollable region that cannot
 * be focused is unusable from the keyboard, and a focusable region with no
 * name is announced as nothing at all (WCAG 2.1.1, 4.1.2; PF02).  So every
 * emitted `<pre>` is `tabindex="0"`, `role="region"` and labelled.  Routing
 * all call sites through this one function keeps that from drifting.
 *
 * @param label  The block's accessible name, e.g. "rust code sample"; it is
 *               escaped here and gets ", scrolls horizontally" appended.
 */
export function preOpen(label: string): string {
  return `<pre tabindex="0" role="region" aria-label="${attr(label)}, scrolls horizontally">`;
}

