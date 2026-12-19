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
import { NOW_BUILDING_LIMITS } from "./now-building-budget.ts";

export type { ActivityContext } from "./activity.ts";
export { NOW_BUILDING_LIMITS, NOW_BUILDING_MAX_BYTES } from "./now-building-budget.ts";

const L = NOW_BUILDING_LIMITS;
const OTHER = "Other work";
const MISSING = `<p class="empty">The activity feed is generated when the site is deployed from the repository's history, so this build does not have one.</p>`;

const n = (value: number) => value.toLocaleString("en-US");

/** UTF-8 length of a string: the unit the page-weight gate measures. */
const encoder = new TextEncoder();
export function byteLength(value: string): number {
  return encoder.encode(value).length;
}

/**
 * Cut `value` to at most `max` code points, ending in "…" when it was cut.
 * Splitting by code point (not UTF-16 unit) never separates a surrogate pair.
 */
export function clip(value: string, max: number): string {
  const chars = [...value];
  return chars.length <= max ? value : `${chars.slice(0, max - 1).join("").trimEnd()}…`;
}

/** The rendered row, or its bare form when the full one is over ROW_BYTES. */
function bounded(full: string, bare: () => string): string {
  return byteLength(full) <= L.rowBytes ? full : bare();
}

/**
 * Take rows in order (newest first) while they fit in `budget` bytes.  Stops at
 * the first row that does not fit, so the rows dropped are always the oldest.
 */
export function fill(rows: readonly string[], budget: number): number {
  let used = 0;
  let taken = 0;
  for (const row of rows) {
    used += byteLength(row);
    if (used > budget) break;
    taken += 1;
  }
  return taken;
}

export function renderNowBuilding(ctx: ActivityContext, _sectionId: string, perGroup: number | null = null): string {
  const compact = perGroup !== null;
  const groupLimit = Math.min(perGroup ?? L.perGroup, L.perGroup);
  const data = ctx.data;
  if (data === null) return MISSING + openPrsBlock(ctx.openPrs);
  const stats = `<ul class="stats" aria-label="Activity summary">
      <li><strong>${n(data.summary.pullRequests + data.summary.botPullRequests)}</strong> pull requests merged to main in the ${data.windowDays} days to ${html(data.asOfDate)}</li>
      <li><strong>${n(data.summary.products)}</strong> products touched</li>
      <li><strong>${n(data.inProgress.length)}</strong> backlog rows in progress</li></ul>`;
  const bots = data.bots.count === 0
    ? ""
    : `<p class="muted">Dependency updates: ${n(data.bots.count)} pull requests opened by ${html(clip(data.bots.label, L.labelChars))}, grouped here and not listed one by one.</p>`;
  return `<p class="muted">Generated from the last ${data.windowDays} days of history on main as of commit <code>${html(data.asOf.slice(0, 11))}</code>, ${html(data.asOfDate)}. A change is shown under a product when it touches the product's paths or names one of its specs; a spec or backlog ID is linked only when a file with that ID exists.</p>
    ${stats}
    ${groupsBlock(data, groupLimit, compact)}
    ${bots}
    ${inProgressBlock(data, compact)}
    ${compact ? "" : openPrsBlock(ctx.openPrs)}${compact ? `<p><a href="${BASE}/factory/now-building/">Everything merged in this window, per product line, with the open pull requests</a>.</p>` : ""}`;
}

/**
 * The merged changes, grouped by product line.  The GROUPS most active lines
 * are shown (most changes in the window; the canonical line order breaks ties
 * and sets the display order), each with its newest `limit` changes.  Those
 * candidates are then admitted newest first, across all groups, until
 * FEED_BYTES is spent, so a busy window drops its oldest changes first.
 */
function groupsBlock(data: Activity, limit: number, compact: boolean): string {
  const groups = [...LINES.map(line => line.name as string), OTHER]
    .map((name, order) => ({ name, order, items: data.items.filter(item => (item.line ?? OTHER) === name) }))
    .filter(group => group.items.length > 0);
  const shown = [...groups].sort((a, b) => b.items.length - a.items.length || a.order - b.order).slice(0, compact ? L.compactGroups : L.groups).sort((a, b) => a.order - b.order);
  const candidates = shown
    .flatMap(group => group.items.slice(0, limit).map((item, rank) => ({ group: group.name, item, rank, row: feedItem(item) })))
    .sort((a, b) => b.item.date.localeCompare(a.item.date) || a.rank - b.rank);
  const admitted = candidates.slice(0, fill(candidates.map(c => c.row), compact ? L.compactFeedBytes : L.feedBytes));
  const blocks = shown.map(group => {
    const rows = admitted.filter(c => c.group === group.name).sort((a, b) => a.rank - b.rank).map(c => c.row);
    const rest = group.items.length - rows.length;
    const more = rest > 0 ? `<li class="muted">and ${n(rest)} more merged in this window.</li>` : "";
    const id = group.name === OTHER ? "other-work" : lineId(group.name);
    return `<div class="activity-group"><h3 id="activity-${id}">${html(group.name)} <span class="muted">(${n(group.items.length)})</span></h3>
      <ul class="recent">${rows.join("")}${more}</ul></div>`;
  });
  const hidden = groups.filter(group => !shown.includes(group));
  if (hidden.length > 0) {
    const count = hidden.reduce((sum, group) => sum + group.items.length, 0);
    blocks.push(`<p class="muted">${n(hidden.length)} quieter product lines had ${n(count)} more changes in this window; their product pages list them.</p>`);
  }
  return blocks.join("\n    ");
}

/** The first `max` entries as `render`, then "+N more" when the list was cut. */
function capped<T>(list: readonly T[], max: number, render: (value: T) => string): string {
  const head = list.slice(0, max).map(render).join(", ");
  return list.length > max ? `${head} +${n(list.length - max)} more` : head;
}

function feedItem(item: FeedItem): string {
  const pr = item.pr === null ? "" : `<a href="${REPO_URL}/pull/${item.pr}">#${item.pr}</a> `;
  const title = html(clip(item.title, L.titleChars));
  const products = capped(item.products, L.productsPerItem, slug => `<a href="${BASE}/products/${attr(slug)}/">${html(slug)}</a>`);
  const ids = capped(item.ids, L.idsPerItem, id => id.path === null
    ? `<span>${html(clip(id.id, L.labelChars))}</span>`
    : `<a href="${REPO_URL}/blob/main/${attr(id.path)}">${html(clip(id.id, L.labelChars))}</a>`);
  const meta = [html(item.date), products === "" ? "" : `product: ${products}`, ids === "" ? "" : `spec or backlog: ${ids}`].filter(part => part !== "").join(" · ");
  return bounded(
    `<li>${pr}${title}<p class="meta">${meta}</p></li>`,
    () => `<li>${pr}${title}<p class="meta">${html(item.date)}</p></li>`,
  );
}

function inProgressBlock(data: Activity, compact: boolean): string {
  if (data.inProgress.length === 0) return "";
  const all = data.inProgress.slice(0, compact ? L.compactInProgress : L.inProgress).map(row => {
    const id = html(clip(row.id, L.labelChars));
    const text = html(clip(row.text, L.titleChars));
    const status = html(clip(row.status, L.labelChars));
    return bounded(
      `<li><a href="${REPO_URL}/blob/main/${attr(row.file)}"><code>${id}</code></a> ${text}<p class="meta">${status}</p></li>`,
      () => `<li><code>${id}</code> ${text}</li>`,
    );
  });
  const rows = all.slice(0, fill(all, compact ? L.compactInProgressBytes : L.inProgressBytes));
  const more = data.inProgress.length > rows.length ? `<li class="muted">and ${n(data.inProgress.length - rows.length)} more rows in the backlog files.</li>` : "";
  return `<div class="activity-group"><h3 id="in-progress">In progress</h3><p class="muted">Backlog rows whose status says in progress or open PR.</p><ul class="recent">${rows.join("")}${more}</ul></div>`;
}

function openPrsBlock(open: OpenPrs | null): string {
  if (open === null) return "";
  // Newest update first (parseOpenPrs sorts), so the budget drops the stalest.
  const all = open.prs.slice(0, L.openPrs).map(pr => {
    const prefix = pr.branchPrefix === null ? "" : ` · branch prefix <code>${html(pr.branchPrefix)}</code>`;
    const head = `<li><a href="${REPO_URL}/pull/${pr.number}">#${pr.number}</a> ${html(clip(pr.title, L.titleChars))}`;
    return bounded(
      `${head}<p class="meta">updated ${html(pr.updatedAt.slice(0, 10))}${prefix}</p></li>`,
      () => `${head}</li>`,
    );
  });
  const rows = all.slice(0, fill(all, L.openPrsBytes));
  const more = open.prs.length > rows.length ? `<li class="muted">and ${n(open.prs.length - rows.length)} more open pull requests.</li>` : "";
  return `<div class="activity-group"><h3 id="open-prs">Open pull requests</h3>
    <p class="muted">A snapshot taken <time datetime="${attr(open.generatedAt)}">${html(open.generatedAt)}</time>; ${n(open.prs.length)} were open. Titles are shown as plain text, shortened to ${L.titleChars} characters; each links to its pull request.</p>
    <ul class="recent">${rows.join("")}${more}</ul></div>`;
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
  // On a capped list (the front page) every free-text field is clipped and the
  // "applied later" PR list is cut, so a row is bounded; the full text is one
  // click away in the lesson file.  The uncapped list keeps the full text.
  const isCapped = limit !== null;
  const rows = shown.map(lesson => {
    const title = isCapped ? clip(lesson.title, L.titleChars) : lesson.title;
    const changeText = isCapped ? clip(lesson.change.text, L.titleChars) : lesson.change.text;
    const later = isCapped ? lesson.appliedLater.slice(0, L.laterPrs) : lesson.appliedLater;
    const laterMore = lesson.appliedLater.length - later.length;
    const pr = lesson.pr === null ? "" : ` · <a href="${REPO_URL}/pull/${lesson.pr}">#${lesson.pr}</a>`;
    const fixed = changeText === "" ? "" : `<p class="meta"><strong>Fixed in the same change:</strong> ${html(changeText)}</p>`;
    const appliedLater = later.length === 0
      ? ""
      : `<p class="meta"><strong>Applied later:</strong> ${later.map(p => `<a href="${REPO_URL}/pull/${p}">#${p}</a>`).join(", ")}${laterMore > 0 ? ` +${n(laterMore)} more` : ""}</p>`;
    return `<li><a href="${REPO_URL}/blob/main/lessons.d/${attr(lesson.file)}.md">${html(title)}</a> <span class="badge evidence-badge">${html(lesson.category)}</span>
      <p class="meta">${html(lesson.date)}${pr}</p>${fixed}${appliedLater}</li>`;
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
