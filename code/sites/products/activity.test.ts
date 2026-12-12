import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { OPEN_PR_PLACEHOLDER, NO_ACTIVITY, activityStrings, loadActivity, parseActivity, parseOpenPrs, recentFor, type ActivityContext } from "./activity.ts";
import { lintText } from "./claims.ts";
import { parseProductModel } from "./model.ts";
import { renderNowBuilding, renderRecentActivity, renderRecentLessons } from "./render-activity.ts";
import { renderProductPage } from "./render-products.ts";
import { readFileSync } from "node:fs";

const sha = "a".repeat(40);
const feed = {
  schemaVersion: 1, asOf: sha, asOfDate: "2026-12-01", windowDays: 14,
  summary: { pullRequests: 3, botPullRequests: 2, withheldTitles: 0, products: 1 },
  items: [
    { pr: 301, title: "feat(kiln): trace reads <b>x</b>", date: "2026-11-30", ids: [{ id: "KILN04", path: "code/specs/KILN04-traced-read-sets.md" }, { id: "KILN99", path: null }], products: ["kiln"], line: "Developer Infrastructure" },
    ...Array.from({ length: 9 }, (_, i) => ({ pr: 200 + i, title: `fix kiln ${i}`, date: "2026-11-29", ids: [], products: ["kiln"], line: "Developer Infrastructure" })),
    { pr: null, title: "direct commit", date: "2026-11-28", ids: [], products: [], line: null },
  ],
  bots: { label: "dependabot", count: 2, prs: [1, 2] },
  inProgress: [{ id: "S0", file: "code/specs/KILN-BACKLOG.md", status: "P0 · In progress", text: "Adaptive sharding <script>" }],
  lessons: {
    added: 2, withChange: 1, sharePercent: 50, laterCitations: 1,
    items: [
      { file: "a-bare-grep", title: "A bare '! grep' never fails", category: "CI & GitHub Actions", date: "2026-11-30", pr: 302,
        change: { files: 3, kinds: ["CI workflow", "tests", "code"], text: "+ CI workflow, + tests, + code, 3 files", withChange: true }, appliedLater: [303] },
      { file: "a-doc", title: "Write the claim", category: "Uncategorised", date: "2026-11-29", pr: null,
        change: { files: 0, kinds: [], text: "", withChange: false }, appliedLater: [] },
    ],
  },
};
const open = { generatedAt: "2026-12-01T06:00:00Z", prs: [
  { number: 9, title: "<img src=x onerror=1> evil", headRefName: "codex/some-branch", updatedAt: "2026-11-30T10:00:00Z", author: "ignored" },
  { number: 10, title: "plain", headRefName: "no-slash", updatedAt: "2026-12-01T01:00:00Z" },
] };
const ctx: ActivityContext = { data: parseActivity(feed), openPrs: parseOpenPrs(open) };

describe("activity parsing", () => {
  it("accepts the feed and the open-PR snapshot", () => {
    expect(ctx.data!.items).toHaveLength(11);
    expect(ctx.openPrs!.prs.map(p => p.number)).toEqual([10, 9]); // newest update first
  });
  it("keeps only a branch prefix, never the full branch name or any author field", () => {
    const prs = ctx.openPrs!.prs;
    expect(prs.find(p => p.number === 9)!.branchPrefix).toBe("codex");
    expect(prs.find(p => p.number === 10)!.branchPrefix).toBeNull();
    expect(JSON.stringify(ctx.openPrs)).not.toMatch(/some-branch|ignored/);
  });
  it("refuses malformed input", () => {
    expect(() => parseActivity({ ...feed, schemaVersion: 2 })).toThrow(/schemaVersion/);
    expect(() => parseActivity({ ...feed, asOf: "abc" })).toThrow(/40-hex/);
    expect(() => parseActivity({ ...feed, items: [{ ...feed.items[0], date: "yesterday" }] })).toThrow(/YYYY-MM-DD/);
    expect(() => parseActivity({ ...feed, items: [{ ...feed.items[0], ids: [{ id: "X1", path: "../etc/passwd" }] }] })).toThrow(/repository-relative/);
    expect(() => parseActivity({ ...feed, items: [{ ...feed.items[0], title: "bad\u0007title" }] })).toThrow(/control characters/);
    expect(() => parseActivity({ ...feed, items: [{ ...feed.items[0], products: ["Not A Slug"] }] })).toThrow(/slug/);
    expect(() => parseActivity({ ...feed, summary: { ...feed.summary, products: -1 } })).toThrow(/non-negative/);
    expect(() => parseOpenPrs({ generatedAt: "now", prs: [] })).toThrow(/UTC timestamp/);
    expect(() => parseOpenPrs({ generatedAt: open.generatedAt, prs: [{ number: 1, title: "t", headRefName: "a/b", updatedAt: "soon" }] })).toThrow(/UTC timestamp/);
  });
  it("withholds hostile open-PR titles instead of failing the build", () => {
    const hostile = [["mail me a", "b.example"].join("@"), ["see ", "~", "/secrets"].join(""), ["see /", "Users", "/someone/x"].join(""), "bell\u0007", "bidi\u202eevil", "zero\u200bwidth", "x".repeat(500), 42, ""];
    const raw = { generatedAt: open.generatedAt, prs: [
      ...hostile.map((title, i) => ({ number: 100 + i, title, headRefName: "a/b", updatedAt: "2026-12-01T02:00:00Z" })),
      { number: 1, title: "A clean title", headRefName: "a/b", updatedAt: "2026-12-01T03:00:00Z" },
    ] };
    const parsed = parseOpenPrs(raw, ["secretword"]);
    expect(parsed.prs.find(p => p.number === 1)!.title).toBe("A clean title");
    for (const p of parsed.prs.filter(p => p.number >= 100)) expect(p.title).toBe(OPEN_PR_PLACEHOLDER);
    expect(parsed.withheldTitles).toBe(hostile.length);
    expect(parseOpenPrs({ ...raw, prs: [{ number: 2, title: "has SecretWord", headRefName: "a/b", updatedAt: "2026-12-01T03:00:00Z" }] }, ["secretword"]).prs[0]!.title).toBe(OPEN_PR_PLACEHOLDER);
    expect(parseOpenPrs(open).withheldTitles).toBe(0);
  });
  it("rejects bidi and zero-width format characters in repository-authored text", () => {
    expect(() => parseActivity({ ...feed, items: [{ ...feed.items[0], title: "bidi\u202eevil" }] })).toThrow(/control characters/);
    expect(() => parseActivity({ ...feed, items: [{ ...feed.items[0], title: "zero\u200bwidth" }] })).toThrow(/control characters/);
  });
  it("loads both files when present and neither when absent", () => {
    const dir = mkdtempSync(join(tmpdir(), "feed-"));
    expect(loadActivity(dir)).toEqual(NO_ACTIVITY);
    writeFileSync(join(dir, "portfolio-activity.json"), JSON.stringify(feed));
    writeFileSync(join(dir, "open-prs.json"), JSON.stringify(open));
    const loaded = loadActivity(dir);
    expect(loaded.data!.asOf).toBe(sha);
    expect(loaded.openPrs!.prs).toHaveLength(2);
  });
  it("selects a product's newest items", () => {
    expect(recentFor(ctx.data!, "kiln", 5).map(i => i.pr)).toEqual([301, 200, 201, 202, 203]);
    expect(recentFor(ctx.data!, "nobody", 5)).toEqual([]);
  });
});

describe("Now building, compact", () => {
  it("caps each product line at perGroup and links the full feed", () => {
    const out = renderNowBuilding(ctx, "now-building", 2);
    expect(out).toContain("and 8 more merged in this window.");
    expect(out).toContain('href="/coding-adventures/factory/now-building/"');
    expect(out).not.toContain('id="open-prs"');
  });
  it("shows everything when perGroup is null", () => {
    expect(renderNowBuilding(ctx, "now-building", null)).not.toContain("/factory/now-building/");
  });
});

describe("Now building", () => {
  const out = renderNowBuilding(ctx, "now-building");
  it("groups by product line, caps each group, and counts the rest", () => {
    expect(out).toContain('id="activity-developer-infrastructure"');
    expect(out).toContain("Developer Infrastructure");
    expect(out).toContain("(10)");
    expect(out).toContain("and 2 more merged in this window.");
    expect(out).toContain('id="activity-other-work"');
    expect(out).toContain("direct commit");
  });
  it("links PRs, resolved IDs and products, and leaves unresolved IDs as plain text", () => {
    expect(out).toContain('href="https://github.com/adhithyan15/coding-adventures/pull/301"');
    expect(out).toContain('href="https://github.com/adhithyan15/coding-adventures/blob/main/code/specs/KILN04-traced-read-sets.md">KILN04</a>');
    expect(out).toContain("<span>KILN99</span>");
    expect(out).toContain('href="/coding-adventures/products/kiln/"');
  });
  it("shows in-progress rows, the grouped bot count and the headline numbers", () => {
    expect(out).toContain('id="in-progress"');
    expect(out).toContain("Dependency updates: 2 pull requests opened by dependabot");
    expect(out).toContain("<strong>5</strong> pull requests merged"); // 3 + 2 bots
  });
  it("escapes every untrusted string and never builds markup from the open-PR snapshot", () => {
    expect(out).not.toContain("<b>x</b>");
    expect(out).not.toContain("<script>");
    expect(out).not.toContain("<img src=x");
    expect(out).toContain("&lt;img src=x onerror=1&gt; evil");
    expect(out).toContain('<time datetime="2026-12-01T06:00:00Z">');
    expect(out).toContain("branch prefix <code>codex</code>");
    expect(out).not.toMatch(/some-branch/);
  });
  it("says so, and still renders, when there is no feed", () => {
    expect(renderNowBuilding(NO_ACTIVITY, "x")).toContain("this build does not have one");
    expect(renderNowBuilding({ data: null, openPrs: ctx.openPrs }, "x")).toContain('id="open-prs"');
    expect(renderRecentLessons(20, NO_ACTIVITY)).toContain("this build does not have one");
  });
});

describe("Recently learned", () => {
  it("shows the headline numbers, the same-change summary and later citations", () => {
    const out = renderRecentLessons(null, ctx);
    expect(out).toContain("<strong>2</strong> lessons added in the 14 days to 2026-12-01");
    expect(out).toContain("<strong>50%</strong>");
    expect(out).toContain("<strong>1</strong> later citations");
    expect(out).toContain("Fixed in the same change:</strong> + CI workflow, + tests, + code, 3 files");
    expect(out).toContain('Applied later:</strong> <a href="https://github.com/adhithyan15/coding-adventures/pull/303">#303</a>');
    expect(out).toContain('href="https://github.com/adhithyan15/coding-adventures/blob/main/lessons.d/a-bare-grep.md"');
  });
  it("omits 'Applied later' and 'Fixed in the same change' when there is nothing to say", () => {
    const out = renderRecentLessons(null, ctx);
    const second = out.slice(out.indexOf("Write the claim"));
    expect(second).not.toContain("Applied later");
    expect(second).not.toContain("Fixed in the same change");
  });
  it("caps the list on /factory/ and points at the full list", () => {
    const out = renderRecentLessons(1, ctx);
    expect(out).toContain("Showing the newest 1 of 2 lessons added in this window.");
    expect(out).not.toContain("Write the claim");
    expect(renderRecentLessons(5, ctx)).not.toContain("Showing the newest");
  });
  it("reports an empty window honestly", () => {
    const empty = parseActivity({ ...feed, lessons: { added: 0, withChange: 0, sharePercent: 0, laterCitations: 0, items: [] } });
    expect(renderRecentLessons(20, { data: empty, openPrs: null })).toContain("No lessons were added in this window.");
  });
});

describe("product Recent activity", () => {
  const kiln = parseProductModel(JSON.parse(readFileSync(new URL("./data/kiln.product", import.meta.url), "utf8")));
  it("shows the last five items, newest first, on the product page", () => {
    const body = renderRecentActivity("kiln", ctx)!;
    expect(body.match(/<li>/g)).toHaveLength(5);
    expect(body).toContain("#301");
    const page = renderProductPage(kiln, [kiln], "", ctx);
    expect(page).toContain('id="recent-title"');
    expect(page).not.toContain("<script");
  });
  it("omits the section with no feed and says so when the product has no items", () => {
    expect(renderProductPage(kiln, [kiln], "")).not.toContain('id="recent"');
    expect(renderRecentActivity("nobody", ctx)).toContain("Nothing merged for this product");
    expect(renderRecentActivity("kiln", NO_ACTIVITY)).toBeNull();
  });
});

describe("feed privacy", () => {
  it("passes every published string through the deny-list", () => {
    expect(lintText(activityStrings(ctx), "feed", [])).toEqual([]);
    const leaky = parseActivity({ ...feed, items: [{ ...feed.items[0], title: "see /Users/someone/x or me@host.org" }] }); // privacy-lint: allow (deliberate fixture)
    const found = lintText(activityStrings({ data: leaky, openPrs: null }), "feed", []).join("\n");
    expect(found).toMatch(/home path/);
    expect(found).toMatch(/email/);
  });
});
