/**
 * render-activity.ts — the "Now building" feed as static HTML (PF-019).
 *
 * Three renderers share this file:
 *
 *   renderNowBuilding     the /factory/ section: the last 14 days grouped by
 *                         product line, the in-progress backlog rows, and the
 *                         open-PR snapshot when one is present.
 *   renderRecentLessons   the "Recently learned" list (/factory/ capped,
 *                         /factory/lessons/ complete) with its headline numbers.
 *   renderRecentActivity  a product page's last five items.
 *
 * Everything is escaped text.  Open-PR titles and branch prefixes come from
 * the GitHub API and are untrusted: they are put through `html()` and never
 * become markup or a link target (the only link is built from the integer PR
 * number).  A build with no feed prints one honest sentence instead of an
 * empty table.
 *
 * Rendering is a pure function of its input: no clock, no network.
 */

import { BASE, REPO_URL, attr, html } from "./site-shell.ts";
import { LINES, lineId } from "./model.ts";
import type { Activity, ActivityContext, FeedItem, OpenPrs } from "./activity.ts";
import { recentFor } from "./activity.ts";

export type { ActivityContext } from "./activity.ts";

const PER_GROUP = 8;
const MAX_IN_PROGRESS = 25;
const MAX_OPEN_PRS = 30;
const OTHER = "Other work";
const MISSING = `<p class="empty">The activity feed is generated when the site is deployed from the repository's history, so this build does not have one.</p>`;

const n = (value: number) => value.toLocaleString("en-US");

export function renderNowBuilding(ctx: ActivityContext, _sectionId: string, perGroup: number | null = null): string {
  const compact = perGroup !== null;
  const groupLimit = perGroup ?? PER_GROUP;
  const data = ctx.data;
  if (data === null) return MISSING + openPrsBlock(ctx.openPrs);
  const stats = `<ul class="stats" aria-label="Activity summary">
      <li><strong>${n(data.summary.pullRequests + data.summary.botPullRequests)}</strong> pull requests merged to main in the ${data.windowDays} days to ${html(data.asOfDate)}</li>
      <li><strong>${n(data.summary.products)}</strong> products touched</li>
      <li><strong>${n(data.inProgress.length)}</strong> backlog rows in progress</li></ul>`;
  const groups = [...LINES.map(line => line.name as string), OTHER].map(name => {
    const items = data.items.filter(item => (item.line ?? OTHER) === name);
    if (items.length === 0) return "";
    const more = items.length > groupLimit ? `<li class="muted">and ${n(items.length - groupLimit)} more merged in this window.</li>` : "";
    const id = name === OTHER ? "other-work" : lineId(name);
    return `<div class="activity-group"><h3 id="activity-${id}">${html(name)} <span class="muted">(${n(items.length)})</span></h3>
      <ul class="recent">${items.slice(0, groupLimit).map(feedItem).join("")}${more}</ul></div>`;
  }).join("\n    ");
  const bots = data.bots.count === 0
    ? ""
    : `<p class="muted">Dependency updates: ${n(data.bots.count)} pull requests opened by ${html(data.bots.label)}, grouped here and not listed one by one.</p>`;
  return `<p class="muted">Generated from the last ${data.windowDays} days of history on main as of commit <code>${html(data.asOf.slice(0, 11))}</code>, ${html(data.asOfDate)}. A change is shown under a product when it touches the product's paths or names one of its specs; a spec or backlog ID is linked only when a file with that ID exists.</p>
    ${stats}
    ${groups}
    ${bots}
    ${inProgressBlock(data, compact ? groupLimit : MAX_IN_PROGRESS)}
    ${compact ? "" : openPrsBlock(ctx.openPrs)}${compact ? `<p><a href="${BASE}/factory/now-building/">Everything merged in this window, per product line, with the open pull requests</a>.</p>` : ""}`;
}

function feedItem(item: FeedItem): string {
  const pr = item.pr === null ? "" : `<a href="${REPO_URL}/pull/${item.pr}">#${item.pr}</a> `;
  const products = item.products.map(slug => `<a href="${BASE}/products/${attr(slug)}/">${html(slug)}</a>`).join(", ");
  const ids = item.ids.map(id => id.path === null
    ? `<span>${html(id.id)}</span>`
    : `<a href="${REPO_URL}/blob/main/${attr(id.path)}">${html(id.id)}</a>`).join(", ");
  const meta = [html(item.date), products === "" ? "" : `product: ${products}`, ids === "" ? "" : `spec or backlog: ${ids}`].filter(part => part !== "").join(" · ");
  return `<li>${pr}${html(item.title)}<p class="meta">${meta}</p></li>`;
}

function inProgressBlock(data: Activity, limit: number): string {
  if (data.inProgress.length === 0) return "";
  const rows = data.inProgress.slice(0, limit).map(row =>
    `<li><a href="${REPO_URL}/blob/main/${attr(row.file)}"><code>${html(row.id)}</code></a> ${html(row.text)}<p class="meta">${html(row.status)}</p></li>`).join("");
  const more = data.inProgress.length > limit ? `<li class="muted">and ${n(data.inProgress.length - limit)} more rows in the backlog files.</li>` : "";
  return `<div class="activity-group"><h3 id="in-progress">In progress</h3><p class="muted">Backlog rows whose status says in progress or open PR.</p><ul class="recent">${rows}${more}</ul></div>`;
}

function openPrsBlock(open: OpenPrs | null): string {
  if (open === null) return "";
  const rows = open.prs.slice(0, MAX_OPEN_PRS).map(pr => {
    const prefix = pr.branchPrefix === null ? "" : ` · branch prefix <code>${html(pr.branchPrefix)}</code>`;
    return `<li><a href="${REPO_URL}/pull/${pr.number}">#${pr.number}</a> ${html(pr.title)}<p class="meta">updated ${html(pr.updatedAt.slice(0, 10))}${prefix}</p></li>`;
  }).join("");
  const more = open.prs.length > MAX_OPEN_PRS ? `<li class="muted">and ${n(open.prs.length - MAX_OPEN_PRS)} more open pull requests.</li>` : "";
  return `<div class="activity-group"><h3 id="open-prs">Open pull requests</h3>
    <p class="muted">A snapshot taken <time datetime="${attr(open.generatedAt)}">${html(open.generatedAt)}</time>; ${n(open.prs.length)} were open. Titles are shown as plain text.</p>
    <ul class="recent">${rows}${more}</ul></div>`;
}

export function renderRecentLessons(limit: number | null, ctx: ActivityContext): string {
  const data = ctx.data;
  if (data === null) return MISSING;
  const lessons = data.lessons;
  const stats = `<ul class="stats" aria-label="Recently learned, in numbers">
      <li><strong>${n(lessons.added)}</strong> lessons added in the ${data.windowDays} days to ${html(data.asOfDate)}</li>
      <li><strong>${lessons.sharePercent}%</strong> added in the same PR as a code, config or test change, not a docs-only PR (${n(lessons.withChange)} of ${n(lessons.added)})</li>
      <li><strong>${n(lessons.laterCitations)}</strong> later citations of a lesson in the same window</li></ul>`;
  if (lessons.items.length === 0) return `${stats}<p class="empty">No lessons were added in this window.</p>`;
  const shown = limit === null ? lessons.items : lessons.items.slice(0, limit);
  const rows = shown.map(lesson => {
    const pr = lesson.pr === null ? "" : ` · <a href="${REPO_URL}/pull/${lesson.pr}">#${lesson.pr}</a>`;
    const fixed = lesson.change.text === "" ? "" : `<p class="meta"><strong>Fixed in the same change:</strong> ${html(lesson.change.text)}</p>`;
    const later = lesson.appliedLater.length === 0
      ? ""
      : `<p class="meta"><strong>Applied later:</strong> ${lesson.appliedLater.map(p => `<a href="${REPO_URL}/pull/${p}">#${p}</a>`).join(", ")}</p>`;
    return `<li><a href="${REPO_URL}/blob/main/lessons.d/${attr(lesson.file)}.md">${html(lesson.title)}</a> <span class="badge evidence-badge">${html(lesson.category)}</span>
      <p class="meta">${html(lesson.date)}${pr}</p>${fixed}${later}</li>`;
  }).join("");
  const note = limit !== null && lessons.items.length > limit
    ? `<p class="muted">Showing the newest ${n(limit)} of ${n(lessons.items.length)} lessons added in this window. The list is capped so the page stays fast; every lesson is a file in <code>lessons.d</code>.</p>`
    : "";
  return `${stats}<ol class="recent">${rows}</ol>${note}`;
}

/** A product page's "Recent activity" section body, or null when there is nothing to show. */
export function renderRecentActivity(slug: string, ctx: ActivityContext): string | null {
  if (ctx.data === null) return null;
  const items = recentFor(ctx.data, slug, 5);
  if (items.length === 0) return `<p class="empty">Nothing merged for this product in the last ${ctx.data.windowDays} days.</p>`;
  return `<p class="asof">The last ${items.length} of the last ${ctx.data.windowDays} days to ${html(ctx.data.asOfDate)}. See <a href="${BASE}/factory/#now-building">everything the factory is building</a>.</p>
    <ul class="recent">${items.map(feedItem).join("")}</ul>`;
}
