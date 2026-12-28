/**
 * now-building-size.test.ts — the /factory/now-building/ page has a size bound.
 *
 * The page is generated from 14 days of main and the live open-PR list, so its
 * input grows with activity.  now-building-budget.ts claims a bound that holds
 * for any input the feed parsers accept; this file checks the claim the only
 * convincing way: it builds the most hostile input the parsers allow, renders
 * the real page through the real document shell and the real stylesheet, and
 * measures the bytes.
 *
 * "Hostile" means every field at its worst at once:
 *
 *   - every product line, plus Other work, with far more changes than shown;
 *   - every title 400 characters (the parser's maximum) of `&`, which escapes to
 *     `&amp;`: 5 bytes per character, the widest of any character;
 *   - PR numbers at 2^53 - 1, the largest the parser accepts;
 *   - 30 products and 30 IDs per change, with long slugs and paths;
 *   - 200 in-progress rows and 300 open PRs, all at full width;
 *   - every count in the summary at its maximum.
 *
 * A second hostile shape uses rows that are each just under the byte budget's
 * row limit, and a third uses many tiny rows, so the bound is not only checked
 * for one row size.
 */

import { resolve } from "node:path";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { createTranspilerLatticeCompiler } from "@coding-adventures/forme-style-lattice/src/transpiler.ts";
import { parseActivity, parseOpenPrs, type ActivityContext } from "./activity.ts";
import { readLessons, repoLessonIo } from "./lessons.ts";
import { LINES } from "./model.ts";
import { NOW_BUILDING_PAGE } from "./now-building-page.ts";
import { parsePageModel } from "./page-model.ts";
import { FACTORY_MAX_BYTES, NOW_BUILDING_COMPACT_MAX_BYTES } from "./now-building-budget.ts";
import { NOW_BUILDING_LIMITS as L, NOW_BUILDING_MAX_BYTES, byteLength, clip, fill, renderNowBuilding, renderRecentLessons } from "./render-activity.ts";
import { renderPage } from "./render-pages.ts";
import { loadSiteCss } from "./site-styles.ts";
import { loadStats } from "./stats.ts";

// fileURLToPath, not URL.pathname: on Windows the pathname is "/D:/...", which
// resolve() turns into "D:\D:\..." (it failed the windows-2025 build).
const here = fileURLToPath(new URL(".", import.meta.url));
const repoRoot = resolve(here, "../../..");
const { stats, ci } = loadStats(resolve(repoRoot, "code/sites/data"));
const lessons = readLessons(repoLessonIo(repoRoot));
const css = await loadSiteCss({
  cssPath: resolve(here, "products.css"),
  latticePaths: [resolve(here, "tokens.lattice")],
  readText: path => readFile(path, "utf8"),
  compiler: createTranspilerLatticeCompiler(),
});

const MAX_INT = Number.MAX_SAFE_INTEGER;
const LONG = "&".repeat(400);
const sha = "f".repeat(40);
const lineNames: (string | null)[] = [...LINES.map(line => line.name as string), null];

/** A feed whose items all look like `item(i)`, with every other field at its worst. */
function hostileFeed(perLine: number, item: (i: number) => { title: string; products: string[]; ids: { id: string; path: string | null }[] }): unknown {
  return {
    schemaVersion: 1, asOf: sha, asOfDate: "2026-12-13", windowDays: MAX_INT,
    summary: { pullRequests: MAX_INT, botPullRequests: MAX_INT, withheldTitles: MAX_INT, products: MAX_INT },
    items: lineNames.flatMap(line => Array.from({ length: perLine }, (_, i) => ({
      pr: MAX_INT - i, date: `2026-12-${String(13 - (i % 13)).padStart(2, "0")}`, line, ...item(i),
    }))),
    bots: { label: LONG, count: MAX_INT, prs: [] },
    inProgress: Array.from({ length: 200 }, (_, i) => ({
      id: LONG, file: `code/specs/${"x".repeat(300)}-${i}.md`, status: LONG, text: LONG,
    })),
    lessons: { added: 0, withChange: 0, sharePercent: 0, laterCitations: 0, items: [] },
  };
}

function hostileOpenPrs(title: string): unknown {
  return {
    generatedAt: "2026-12-13T06:00:00.123456789Z",
    prs: Array.from({ length: 300 }, (_, i) => ({
      number: MAX_INT - i, title, headRefName: `${"b".repeat(20)}/x`, updatedAt: "2026-12-13T06:00:00.123456789Z",
    })),
  };
}

const wide = (i: number) => ({
  title: LONG,
  products: Array.from({ length: 30 }, (_, j) => `${"p".repeat(200)}-${j}`),
  ids: Array.from({ length: 30 }, (_, j) => ({ id: LONG, path: `code/specs/${"s".repeat(300)}-${i}-${j}.md` })),
});
// Three short links and a clipped title: rows that stay in their full form, as
// large as a full-form row gets with realistic slugs and paths.
const nearLimit = (i: number) => ({
  title: `feat(x): ${"&".repeat(150)}`,
  products: ["a-product-slug", "another-product", "a-third-product", "fourth"],
  ids: Array.from({ length: 5 }, (_, j) => ({ id: `PF${i}-${j}`, path: `code/specs/PF${i}-${j}-a-spec-file-name.md` })),
});
const tiny = () => ({ title: "x", products: [], ids: [] });

function renderFull(activity: ActivityContext): string {
  return renderPage(NOW_BUILDING_PAGE, { css, stats, ci, lessons, activity });
}

const shapes: [string, ActivityContext][] = [
  ["maximal fields", { data: parseActivity(hostileFeed(500, wide)), openPrs: parseOpenPrs(hostileOpenPrs(LONG)) }],
  ["near-limit rows", { data: parseActivity(hostileFeed(500, nearLimit)), openPrs: parseOpenPrs(hostileOpenPrs("&".repeat(119))) }],
  ["many tiny rows", { data: parseActivity(hostileFeed(500, tiny)), openPrs: parseOpenPrs(hostileOpenPrs("x")) }],
];

describe("the /factory/now-building/ size bound", () => {
  for (const [name, activity] of shapes) {
    it(`holds for ${name}`, () => {
      const page = renderFull(activity);
      expect(byteLength(page)).toBeLessThanOrEqual(NOW_BUILDING_MAX_BYTES);
      // The rows really are capped by the budget, and the page still says how
      // many it left out.
      expect(page).toContain("more merged in this window.");
      expect(page).toContain("more rows in the backlog files.");
      expect(page).toContain("more open pull requests.");
    });
  }

  it("has headroom of no more than 20% over the worst case, so the bound stays honest", () => {
    const worst = Math.max(...shapes.map(([, activity]) => byteLength(renderFull(activity))));
    expect(worst).toBeGreaterThan(NOW_BUILDING_MAX_BYTES * 0.8);
  });

  it("keeps every list row under the row limit and every list under its budget", () => {
    const body = renderNowBuilding(shapes[0]![1], "now-building");
    const rows = body.match(/<li>[\s\S]*?<\/li>/g) ?? [];
    expect(rows.length).toBeGreaterThan(0);
    for (const row of rows) expect(byteLength(row)).toBeLessThanOrEqual(L.rowBytes);
    const section = (id: string) => body.slice(body.indexOf(`id="${id}"`));
    const sum = (html: string) => (html.match(/<li>[\s\S]*?<\/li>/g) ?? []).reduce((n, row) => n + byteLength(row), 0);
    expect(sum(section("open-prs"))).toBeLessThanOrEqual(L.openPrsBytes);
    expect(sum(section("in-progress").slice(0, section("in-progress").indexOf("</ul>")))).toBeLessThanOrEqual(L.inProgressBytes);
    expect(sum(body.slice(0, body.indexOf('id="in-progress"')))).toBeLessThanOrEqual(L.feedBytes);
  });

  it("shows the most active product lines, at most GROUPS of them", () => {
    const busy = parseActivity({
      ...(hostileFeed(1, tiny) as object),
      items: lineNames.flatMap((line, k) => Array.from({ length: k + 1 }, (_, i) => ({ pr: 1000 * k + i, title: `t${k}-${i}`, date: "2026-12-01", ids: [], products: [], line }))),
    });
    const out = renderNowBuilding({ data: busy, openPrs: null }, "now-building");
    const shown = (out.match(/<h3 id="activity-/g) ?? []).length;
    expect(shown).toBe(Math.min(lineNames.length, L.groups));
    // The busiest group (Other work, which has the most items here) is always shown.
    expect(out).toContain('id="activity-other-work"');
  });
});

describe("the size helpers", () => {
  it("clips by code point, never splitting a surrogate pair, and marks the cut", () => {
    expect(clip("short", 10)).toBe("short");
    expect(clip("abcdef", 4)).toBe("abc…");
    expect(clip("ab  cdef", 4)).toBe("ab…");
    expect(clip("😀".repeat(5), 3)).toBe("😀😀…");
    expect([...clip("😀".repeat(5), 3)]).toHaveLength(3);
  });
  it("measures UTF-8 bytes", () => {
    expect(byteLength("a")).toBe(1);
    expect(byteLength("é")).toBe(2);
    expect(byteLength("…")).toBe(3);
    expect(byteLength("😀")).toBe(4);
  });
  it("fills a budget newest first and stops at the first row that does not fit", () => {
    expect(fill(["aaa", "bbb", "c"], 6)).toBe(2);
    expect(fill(["aaa", "bbbb", "c"], 6)).toBe(1);
    expect(fill([], 6)).toBe(0);
    expect(fill(["a", "b"], 100)).toBe(2);
  });
});

describe("the real feed shape", () => {
  it("drops the oldest changes first when the budget binds", () => {
    const items = Array.from({ length: 200 }, (_, i) => ({
      pr: 5000 - i, title: `change ${i} ${"y".repeat(100)}`, date: `2026-12-${String(13 - Math.floor(i / 16)).padStart(2, "0")}`,
      ids: [1, 2, 3].map(j => ({ id: `PF${j}`, path: `code/specs/PF${j}-a-spec.md` })), products: ["kiln", "forme", "warrant"], line: lineNames[i % lineNames.length],
    }));
    const data = parseActivity({ ...(hostileFeed(0, tiny) as object), items });
    const out = renderNowBuilding({ data, openPrs: null }, "now-building");
    const shown = [...out.matchAll(/pull\/(\d+)">#/g)].map(m => Number(m[1]));
    expect(shown.length).toBeGreaterThan(0);
    expect(shown.length).toBeLessThan(lineNames.length * L.perGroup);
    // Everything shown is at least as new as every candidate left out.
    const day = (pr: number) => Number(items.find(item => item.pr === pr)!.date.slice(8));
    const oldestShown = Math.min(...shown.map(day));
    const candidates = lineNames.flatMap(line => items.filter(item => item.line === line).slice(0, L.perGroup));
    const dropped = candidates.filter(item => !shown.includes(item.pr));
    expect(dropped.length).toBeGreaterThan(0);
    for (const item of dropped) expect(day(item.pr)).toBeLessThanOrEqual(oldestShown);
  });
});

// ---------------------------------------------------------------------------
// /factory/ (the front page) has a byte budget too.
//
// Lighthouse scores /factory/ on document bytes and the gate needs 0.97, which
// the page only reached with no headroom (53 KB, then 64 KB once the feed grew).
// The compact "Now building" block and the capped "Recently learned" list are
// the only parts of the page that grow with repository activity, so bounding
// them bounds the page.  The rest (charts, tables, prose) changes only by hand
// or by one monthly point.
// ---------------------------------------------------------------------------

const factoryPage = parsePageModel(JSON.parse(await readFile(resolve(here, "data/pages/factory.page"), "utf8")), "factory.page");

/** A feed with the lesson fields at their widest (400 characters, 500 later citations). */
function hostileLessonFeed(item: (i: number) => { title: string; products: string[]; ids: { id: string; path: string | null }[] }): unknown {
  const feed = hostileFeed(500, item) as { lessons: unknown };
  feed.lessons = {
    added: MAX_INT, withChange: MAX_INT, sharePercent: 100, laterCitations: MAX_INT,
    items: Array.from({ length: 400 }, (_, i) => ({
      file: `lesson-${i}`, title: LONG, category: "c".repeat(40), date: "2026-12-13", pr: MAX_INT - i,
      change: { files: MAX_INT, kinds: [], text: LONG, withChange: true },
      appliedLater: Array.from({ length: 500 }, (_, j) => MAX_INT - j),
    })),
  };
  return feed;
}

describe("the /factory/ size bound", () => {
  for (const [name, item] of [["maximal fields", wide], ["near-limit rows", nearLimit], ["many tiny rows", tiny]] as const) {
    it(`holds for ${name}`, () => {
      const activity: ActivityContext = { data: parseActivity(hostileLessonFeed(item)), openPrs: parseOpenPrs(hostileOpenPrs(LONG)) };
      const page = renderPage(factoryPage, { css, stats, ci, lessons, activity });
      expect(byteLength(page)).toBeLessThanOrEqual(FACTORY_MAX_BYTES);
      // Nothing is lost: the full feed is linked, and the cut is announced.
      expect(page).toContain('href="/coding-adventures/factory/now-building/"');
      expect(page).toContain("more merged in this window.");
    });
  }

  it("keeps the compact Now building fragment under its own bound", () => {
    for (const item of [wide, nearLimit, tiny]) {
      const data = parseActivity(hostileLessonFeed(item));
      expect(byteLength(renderNowBuilding({ data, openPrs: null }, "now-building", 2))).toBeLessThanOrEqual(NOW_BUILDING_COMPACT_MAX_BYTES);
    }
  });

  it("shows at most the compact number of lines, changes per line and backlog rows", () => {
    const out = renderNowBuilding({ data: parseActivity(hostileLessonFeed(tiny)), openPrs: null }, "now-building", 2);
    expect((out.match(/<h3 id="activity-/g) ?? []).length).toBe(L.compactGroups);
    expect((out.match(/<li><a href="[^"]*\/pull\//g) ?? []).length).toBeLessThanOrEqual(L.compactGroups * 2);
    expect(out).not.toContain('id="open-prs"');
  });

  it("clips lessons on a capped list but keeps the full text on the uncapped one", () => {
    const data = parseActivity(hostileLessonFeed(tiny));
    const capped = renderRecentLessons(3, { data, openPrs: null });
    expect((capped.match(/<li><a href="[^"]*lessons\.d\//g) ?? []).length).toBe(3);
    expect(capped).not.toContain(LONG.replaceAll("&", "&amp;"));
    expect(capped).toContain("+497 more");
    expect(renderRecentLessons(null, { data, openPrs: null })).toContain(LONG.replaceAll("&", "&amp;"));
  });
});
