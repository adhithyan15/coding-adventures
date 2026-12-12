/**
 * render-pages.ts — page models (page-model.ts) → static HTML.
 *
 * Three jobs:
 *
 *   1. Turn the small block vocabulary into semantic HTML.
 *   2. Draw the generated charts as inline SVG, each with a data table beside
 *      it, so nothing is conveyed by the picture alone.
 *   3. Substitute `{{stat:...}}` tokens from portfolio-stats.json.  An unknown
 *      key stops the build, so a page can never print a number nobody measured.
 *
 * Rendering is a pure function of (page, context), so the output is
 * deterministic: nothing here reads a clock or the file system.
 *
 * Accessibility notes.  Every chart is an `<svg role="img">` with a `<title>`
 * and `<desc>`, the series differ by line style and marker shape as well as
 * colour, and the same numbers are in a real `<table>` inside a `<details>`
 * element (no script needed).  The workflow diagram is an ordered list: the
 * list *is* the text equivalent of the picture.
 */

import { BASE, REPO_URL, SITE_ORIGIN, attr, document, html, preOpen } from "./site-shell.ts";
import { INLINE, type Block, type ChartId, type PageModel, type Section } from "./page-model.ts";
import { categoryCounts, type Lesson } from "./lessons.ts";
import type { PortfolioStats, CiSeries } from "./stats.ts";
import { renderNowBuilding, renderRecentLessons } from "./render-activity.ts";
import type { ActivityContext } from "./activity.ts";

export interface PageContext {
  readonly css: string;
  readonly stats: PortfolioStats;
  readonly ci: CiSeries;
  readonly lessons: readonly Lesson[];
  readonly activity: ActivityContext;
}

export function renderPage(page: PageModel, ctx: PageContext): string {
  const text = (value: string) => inline(value, ctx.stats);
  const toc = page.sections.length < 3
    ? ""
    : `<nav class="toc" aria-label="On this page"><ol>${page.sections.map(s => `<li><a href="#${attr(s.id)}">${text(s.title)}</a></li>`).join("")}</ol></nav>`;
  const sections = page.sections.map(s => renderSection(s, ctx)).join("\n    ");
  const body = `<main id="main">
    <article>
    <header class="page-head"><h1>${text(page.title)}</h1>
    <p class="lede">${text(page.lede)}</p>${toc}</header>
    ${sections}
    </article>
  </main>`;
  return document({
    title: `${plain(page.title)} · Coding Adventures`,
    description: plain(page.description),
    canonical: `${SITE_ORIGIN}${BASE}/${page.route}/`,
    css: ctx.css,
    body,
  });
}

export function pageDescription(page: PageModel): string {
  return plain(page.description);
}

function renderSection(section: Section, ctx: PageContext): string {
  const body = section.blocks.map(block => renderBlock(block, ctx, section.id)).join("");
  return `<section id="${attr(section.id)}" aria-labelledby="${attr(section.id)}-title"><h2 id="${attr(section.id)}-title">${inline(section.title, ctx.stats)}</h2>${body}</section>`;
}

function renderBlock(block: Block, ctx: PageContext, sectionId: string): string {
  const text = (value: string) => inline(value, ctx.stats);
  switch (block.t) {
    case "p":
      return `<p>${text(block.text)}</p>`;
    case "callout":
      return `<p class="callout">${text(block.text)}</p>`;
    case "ul":
    case "ol":
      return `<${block.t}>${block.items.map(item => `<li>${text(item)}</li>`).join("")}</${block.t}>`;
    case "code":
      return `${preOpen("Code sample")}<code>${html(block.text)}</code></pre>`;
    case "table":
      return `<div class="table-wrap" role="region" aria-label="${attr(plain(block.caption))}" tabindex="0"><table><caption>${text(block.caption)}</caption>
      <thead><tr>${block.head.map(h => `<th scope="col">${text(h)}</th>`).join("")}</tr></thead>
      <tbody>${block.rows.map(row => `<tr>${row.map((cell, i) => i === 0 ? `<th scope="row">${text(cell)}</th>` : `<td>${text(cell)}</td>`).join("")}</tr>`).join("\n      ")}</tbody></table></div>`;
    case "flow":
      return `<figure class="flow"><figcaption>${text(block.label)}</figcaption><ol class="steps">${block.steps.map(step =>
        `<li><strong>${text(step.title)}</strong><span>${text(step.text)}</span></li>`).join("")}</ol></figure>`;
    case "chart":
      return renderChart(block.id, ctx);
    case "lessons-categories":
      return renderCategories(ctx.lessons);
    case "lessons-top":
      return renderTop(block, ctx);
    case "recent-lessons":
      return renderRecentLessons(block.limit, ctx.activity);
    case "now-building":
      return renderNowBuilding(ctx.activity, sectionId, block.perGroup);
  }
}

// ─── inline text and stats ──────────────────────────────────────────────

/** Escape `text` and apply the three inline markups. */
export function inline(text: string, stats: PortfolioStats): string {
  let out = "";
  let last = 0;
  for (const match of text.matchAll(INLINE)) {
    const at = match.index ?? 0;
    out += html(text.slice(last, at));
    if (match[1] !== undefined) out += `<code>${html(match[1])}</code>`;
    else if (match[2] !== undefined) out += `<a href="${attr(site(match[3]!))}">${html(match[2])}</a>`;
    else out += html(statValue(stats, match[4]!));
    last = at + match[0].length;
  }
  return out + html(text.slice(last));
}

/** The text of a field with the markup removed (for titles and meta tags). */
export function plain(text: string): string {
  return text.replace(INLINE, (_all, code, label, _href, stat) => code ?? label ?? `{{stat:${stat}}}`);
}

/** Root-relative links are written without the repository prefix. */
function site(href: string): string {
  return href.startsWith("/") ? `${BASE}${href}` : href;
}

/** Look a dotted path up in the stats file; numbers get thousands separators. */
export function statValue(stats: PortfolioStats, path: string): string {
  let at: unknown = stats;
  for (const key of path.split(".")) {
    if (typeof at !== "object" || at === null || !(key in at)) throw new Error(`stat token {{stat:${path}}} is not in portfolio-stats.json`);
    at = (at as Record<string, unknown>)[key];
  }
  if (typeof at === "number") return at.toLocaleString("en-US");
  if (typeof at === "string") return at;
  throw new Error(`stat token {{stat:${path}}} is not a number or string`);
}

// ─── lessons ────────────────────────────────────────────────────────────

function renderCategories(lessons: readonly Lesson[]): string {
  const counts = categoryCounts(lessons);
  const rows = counts.map(c => `<tr><th scope="row">${html(c.category)}</th><td>${c.count.toLocaleString("en-US")}</td></tr>`).join("\n      ");
  return `<div class="table-wrap" role="region" aria-label="Lessons per category" tabindex="0"><table><caption>Lessons per category, counted from the <code>category:</code> line of every file in <code>lessons.d/</code> when this page was built (${lessons.length.toLocaleString("en-US")} files).</caption>
      <thead><tr><th scope="col">Category</th><th scope="col">Lessons</th></tr></thead>
      <tbody>${rows}</tbody></table></div>`;
}

function renderTop(block: Extract<Block, { t: "lessons-top" }>, ctx: PageContext): string {
  const byFile = new Map(ctx.lessons.map(l => [l.file, l]));
  const items = block.items.map(item => {
    const lesson = byFile.get(item.file);
    if (lesson === undefined) throw new Error(`lessons-top: lessons.d/${item.file}.md is not a tracked lesson`);
    const pr = item.pr === null ? "" : ` <a href="${REPO_URL}/pull/${item.pr}">PR #${item.pr}</a>`;
    return `<li class="lesson"><h3><a href="${lessonUrl(lesson.file)}">${html(lesson.title)}</a></h3>
      <p class="meta"><span class="badge evidence-badge">${html(lesson.category)}</span>${pr}</p>
      <p>${inline(item.takeaway, ctx.stats)}</p></li>`;
  }).join("\n    ");
  return `<ol class="lessons">${items}</ol>`;
}

export function lessonUrl(file: string): string {
  return `${REPO_URL}/blob/main/lessons.d/${attr(file)}.md`;
}

// ─── charts ─────────────────────────────────────────────────────────────

const fmt = (n: number) => n.toLocaleString("en-US");

interface Series {
  readonly name: string;
  readonly cls: "s1" | "s2" | "s3";
  readonly values: readonly (number | null)[];
}

interface LineSpec {
  readonly id: string;
  readonly title: string;
  readonly desc: string;
  readonly yLabel: string;
  /** Numeric x positions, ascending (days or month index). */
  readonly xs: readonly number[];
  readonly xLabels: readonly string[];
  readonly series: readonly Series[];
  readonly tableHead: readonly string[];
  readonly tableRows: readonly (readonly string[])[];
  readonly note: string;
}

function renderChart(id: ChartId, ctx: PageContext): string {
  switch (id) {
    case "ci": return lineChart(ciSpec(ctx));
    case "growth": return lineChart(growthSpec(ctx));
    case "ladder": return ladderChart(ctx);
  }
}

function ciSpec(ctx: PageContext): LineSpec {
  const rows = ctx.ci.series;
  const day = (date: string) => Date.parse(`${date}T00:00:00Z`) / 86_400_000;
  return {
    id: "ci",
    title: "Pull-request CI wall-clock minutes, median and 90th percentile",
    desc: `Two lines over ${rows.length} dates from ${rows[0]!.date} to ${rows[rows.length - 1]!.date}. The median rises from ${rows[0]!.p50Minutes} to ${rows[rows.length - 1]!.p50Minutes} minutes and the 90th percentile from ${rows[0]!.p90Minutes} to ${rows[rows.length - 1]!.p90Minutes} minutes. The same numbers are in the table below.`,
    yLabel: "minutes",
    xs: rows.map(r => day(r.date)),
    xLabels: rows.map(r => r.date.slice(5)),
    series: [
      { name: "p90 (slowest 10% of runs)", cls: "s2", values: rows.map(r => r.p90Minutes) },
      { name: "p50 (median)", cls: "s1", values: rows.map(r => r.p50Minutes) },
    ],
    tableHead: ["Date", "p50 (min)", "p90 (min)", "Runs sampled"],
    tableRows: rows.map(r => [r.date, fmt(r.p50Minutes), fmt(r.p90Minutes), fmt(r.n)]),
    note: "Wall-clock time includes time spent waiting in the queue for a runner, not only compute.",
  };
}

function growthSpec(ctx: PageContext): LineSpec {
  const rows = ctx.stats.growth;
  return {
    id: "growth",
    title: "Repository growth by month end: specs and BUILD files",
    desc: `Two lines over ${rows.length} month ends from ${rows[0]!.month} to ${rows[rows.length - 1]!.month}. BUILD files grow from ${fmt(rows[0]!.buildFiles)} to ${fmt(rows[rows.length - 1]!.buildFiles)} and specs from ${fmt(rows[0]!.specs)} to ${fmt(rows[rows.length - 1]!.specs)}. The same numbers are in the table below.`,
    yLabel: "files",
    xs: rows.map((_, i) => i),
    xLabels: rows.map(r => r.month.slice(5)),
    series: [
      { name: "BUILD files", cls: "s1", values: rows.map(r => r.buildFiles) },
      { name: "Specs", cls: "s2", values: rows.map(r => r.specs) },
    ],
    tableHead: ["Month end", "BUILD files", "Packages", "Specs", "Lesson files"],
    tableRows: rows.map(r => [r.month, fmt(r.buildFiles), fmt(r.packages), fmt(r.specs), r.lessonShards === null ? "not counted" : fmt(r.lessonShards)]),
    note: "Counted from git trees at the last first-parent commit of each month (the method is in portfolio-stats.json). All months are in 2026.",
  };
}

/** One decimal place, with a trailing ".0" dropped: "56" not "56.0". */
function num(value: number): string {
  return value.toFixed(1).replace(/\.0$/, "");
}

function niceMax(value: number): number {
  const exp = 10 ** Math.floor(Math.log10(Math.max(value, 1)));
  for (const step of [1, 2, 2.5, 5, 10]) if (step * exp >= value) return step * exp;
  return 10 * exp;
}

function lineChart(spec: LineSpec): string {
  const W = 640, H = 320, L = 56, R = 70, T = 16, B = 44;
  const all = spec.series.flatMap(s => s.values.filter((v): v is number => v !== null));
  const yMax = niceMax(Math.max(...all));
  const x0 = Math.min(...spec.xs), x1 = Math.max(...spec.xs);
  const X = (x: number) => L + ((x - x0) / Math.max(x1 - x0, 1)) * (W - L - R);
  const Y = (y: number) => T + (1 - y / yMax) * (H - T - B);
  const parts: string[] = [];
  for (let i = 0; i <= 4; i++) {
    const v = (yMax / 4) * i;
    parts.push(`<line class="grid" x1="${L}" x2="${W - R}" y1="${num(Y(v))}" y2="${num(Y(v))}"/><text class="tick" x="${L - 6}" y="${num(Y(v) + 4)}" text-anchor="end">${fmt(v)}</text>`);
  }
  spec.xs.forEach((x, i) => {
    parts.push(`<text class="tick" x="${num(X(x))}" y="${H - B + 18}" text-anchor="middle">${html(spec.xLabels[i]!)}</text>`);
  });
  parts.push(`<text class="tick" x="${L}" y="${T - 4}" text-anchor="start">${html(spec.yLabel)}</text>`);
  for (const s of spec.series) {
    const pts = s.values.flatMap((v, i) => v === null ? [] : [[X(spec.xs[i]!), Y(v)] as const]);
    parts.push(`<polyline class="line ${s.cls}" fill="none" points="${pts.map(p => `${num(p[0])},${num(p[1])}`).join(" ")}"/>`);
    // One <g> carries the series class, so each marker is a bare circle or rect
    // (fill and stroke are inherited from the group): about 20 bytes less per point.
    parts.push(`<g class="${s.cls}">${pts.map(([px, py]) => s.cls === "s1"
      ? `<circle cx="${num(px)}" cy="${num(py)}" r="4"/>`
      : `<rect x="${num(px - 4)}" y="${num(py - 4)}" width="8" height="8"/>`).join("")}</g>`);
    const last = pts[pts.length - 1]!;
    parts.push(`<text class="label ${s.cls}" x="${num(last[0] + 8)}" y="${num(last[1] + 4)}">${fmt(s.values[s.values.length - 1]!)}</text>`);
  }
  const legend = spec.series.map(s => `<li><svg class="swatch" width="28" height="12" viewBox="0 0 28 12" aria-hidden="true"><line class="line ${s.cls}" x1="2" x2="26" y1="6" y2="6"/></svg> ${html(s.name)}</li>`).join("");
  return `<figure class="chart" id="chart-${spec.id}">
    <svg viewBox="0 0 ${W} ${H}" role="img" aria-labelledby="chart-${spec.id}-t chart-${spec.id}-d"><title id="chart-${spec.id}-t">${html(spec.title)}</title><desc id="chart-${spec.id}-d">${html(spec.desc)}</desc>${parts.join("")}</svg>
    <figcaption><strong>${html(spec.title)}.</strong> ${html(spec.note)}</figcaption>
    <ul class="legend" aria-label="Legend">${legend}</ul>
    ${dataTable(spec.id, spec.tableHead, spec.tableRows)}
  </figure>`;
}

/** Horizontal bars for the Rust dependency ladder, plus the table. */
function ladderChart(ctx: PageContext): string {
  const l = ctx.stats.rustDependencyLadder;
  const withRegistry = l.crates - l.withoutRegistryDepsAnyKind;
  const bars = [
    { label: "All Rust crates", value: l.crates },
    { label: "No non-path dependency of any kind", value: l.withoutRegistryDepsAnyKind },
    { label: "At least one registry dependency (any kind)", value: withRegistry },
    { label: "A registry dependency at run time", value: l.withRegistryRuntimeDeps },
  ];
  const W = 640, rowH = 34, L = 290, T = 8;
  const H = T + rowH * bars.length + 8;
  const X = (v: number) => (v / l.crates) * (W - L - 70);
  const body = bars.map((b, i) => {
    const y = T + i * rowH;
    return `<text class="tick" x="${L - 8}" y="${y + 19}" text-anchor="end">${html(b.label)}</text><rect class="bar s${i % 2 === 0 ? 1 : 2}" x="${L}" y="${y + 4}" width="${Math.max(X(b.value), 2).toFixed(1)}" height="20"/><text class="label" x="${(L + X(b.value) + 6).toFixed(1)}" y="${y + 19}">${fmt(b.value)}</text>`;
  }).join("");
  const title = "Rust crates by third-party dependency";
  const desc = `Of ${fmt(l.crates)} Rust crates, ${fmt(l.withoutRegistryDepsAnyKind)} have no non-path dependency of any kind, ${fmt(withRegistry)} have at least one registry dependency, and ${fmt(l.withRegistryRuntimeDeps)} have one at run time.`;
  return `<figure class="chart" id="chart-ladder">
    <svg viewBox="0 0 ${W} ${H}" role="img" aria-labelledby="chart-ladder-t chart-ladder-d"><title id="chart-ladder-t">${html(title)}</title><desc id="chart-ladder-d">${html(desc)}</desc>${body}</svg>
    <figcaption><strong>${html(title)}.</strong> Counted from each crate's <code>Cargo.toml</code> at commit <code>${html(ctx.stats.commit.slice(0, 11))}</code>. A dependency with a <code>path</code> is inside this repository and is not counted as third-party.</figcaption>
    ${dataTable("ladder", ["Group", "Crates"], bars.map(b => [b.label, fmt(b.value)]))}
  </figure>`;
}

function dataTable(id: string, head: readonly string[], rows: readonly (readonly string[])[]): string {
  return `<details class="data"><summary>Data table for this chart</summary><div class="table-wrap" role="region" aria-label="Chart data" tabindex="0"><table id="data-${id}">
      <thead><tr>${head.map(h => `<th scope="col">${html(h)}</th>`).join("")}</tr></thead>
      <tbody>${rows.map(row => `<tr>${row.map((c, i) => i === 0 ? `<th scope="row">${html(c)}</th>` : `<td>${html(c)}</td>`).join("")}</tr>`).join("")}</tbody></table></div></details>`;
}
