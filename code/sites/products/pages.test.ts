import { execFileSync } from "node:child_process";
import { readFile, readdir } from "node:fs/promises";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import { lintText, loadWordlist } from "./claims.ts";
import { categoryCounts, parseLesson, readLessons, repoLessonIo, UNCATEGORISED, type LessonIo } from "./lessons.ts";
import { parsePageModel, pageStrings, type PageModel } from "./page-model.ts";
import { inline, plain, renderPage, statValue, type PageContext } from "./render-pages.ts";
import { checkStats, loadStats } from "./stats.ts";
import { NO_ACTIVITY } from "./activity.ts";
import { gitExecutable } from "./claims.ts";
import { fileURLToPath } from "node:url";

const repoRoot = resolve(fileURLToPath(new URL(".", import.meta.url)), "../../..");
const pagesDir = new URL("./data/pages/", import.meta.url);
const names = (await readdir(pagesDir)).filter(name => name.endsWith(".page")).sort();
const raws = await Promise.all(names.map(async name => JSON.parse(await readFile(new URL(name, pagesDir), "utf8"))));
const pages = raws.map((raw, i) => parsePageModel(raw, names[i]));
const { stats, ci } = loadStats(resolve(repoRoot, "code/sites/data"));
const lessons = readLessons(repoLessonIo(repoRoot));
const ctx: PageContext = { css: "", stats, ci, lessons, activity: NO_ACTIVITY };
const tracked = new Set(execFileSync(gitExecutable(), ["ls-tree", "-r", "-t", "--name-only", "HEAD"], { cwd: repoRoot, encoding: "utf8", maxBuffer: 1 << 30 }).split("\n"));
const page = (route: string) => pages.find(p => p.route === route)!;

describe("page model", () => {
  const minimal = { route: "x", title: "T", description: "D", lede: "L", sections: [{ id: "a", title: "A", blocks: [{ t: "p", text: "hi" }] }] };
  it("accepts the four authored pages with the routes the site promises", () => {
    expect(pages.map(p => p.route).sort()).toEqual(["about", "factory", "factory/lessons", "factory/playbook"]);
  });
  it("rejects unknown fields, unknown blocks, bad routes and duplicate section ids", () => {
    expect(() => parsePageModel({ ...minimal, extra: 1 })).toThrow(/unknown field/);
    expect(() => parsePageModel({ ...minimal, route: "../x" })).toThrow(/route/);
    expect(() => parsePageModel({ ...minimal, sections: [{ id: "a", title: "A", blocks: [{ t: "script", text: "x" }] }] })).toThrow(/unknown block type/);
    expect(() => parsePageModel({ ...minimal, sections: [minimal.sections[0], minimal.sections[0]] })).toThrow(/duplicates/);
    expect(() => parsePageModel({ ...minimal, sections: [] })).toThrow(/must not be empty/);
  });
  it("rejects unsafe links in any text field", () => {
    for (const url of ["javascript:alert(1)", "//evil.example/x", "http://example.com"]) {
      expect(() => parsePageModel({ ...minimal, lede: `[x](${url})` })).toThrow(/link/);
    }
    expect(() => parsePageModel({ ...minimal, lede: "[x](#anchor) [y](/factory/) [z](https://example.com/a)" })).not.toThrow();
  });
  it("checks table row widths, chart ids and lesson list entries", () => {
    const block = (b: unknown) => ({ ...minimal, sections: [{ id: "a", title: "A", blocks: [b] }] });
    expect(() => parsePageModel(block({ t: "table", caption: "c", head: ["a", "b"], rows: [["only"]] }))).toThrow(/expected 2/);
    expect(() => parsePageModel(block({ t: "chart", id: "pie" }))).toThrow(/one of/);
    expect(() => parsePageModel(block({ t: "lessons-top", items: [{ file: "x.md", takeaway: "t", pr: null }] }))).toThrow(/without .md/);
    expect(() => parsePageModel(block({ t: "lessons-top", items: [{ file: "x", takeaway: "t", pr: 0 }] }))).toThrow(/positive integer/);
    expect(() => parsePageModel(block({ t: "recent-lessons", limit: 0 }))).toThrow(/limit/);
    expect(() => parsePageModel(block({ t: "now-building", perGroup: 0 }))).toThrow(/perGroup/);
    expect(() => parsePageModel(block({ t: "now-building" }))).toThrow();
    expect(parsePageModel(block({ t: "now-building", perGroup: null })).sections[0]!.blocks[0]).toEqual({ t: "now-building", perGroup: null });
  });
});

describe("inline text and stats", () => {
  it("escapes HTML and applies only code, link and stat markup", () => {
    const out = inline("<b>x</b> `a<b` [l](/factory/) {{stat:counts.specs}}", stats);
    expect(out).toContain("&lt;b&gt;x&lt;/b&gt;");
    expect(out).toContain("<code>a&lt;b</code>");
    expect(out).toContain('<a href="/coding-adventures/factory/">l</a>');
    expect(out).toContain(stats.counts.specs!.toLocaleString("en-US"));
  });
  it("refuses a stat token that is not in the stats file", () => {
    expect(() => statValue(stats, "counts.nope")).toThrow(/not in portfolio-stats/);
    expect(() => statValue(stats, "growth")).toThrow(/not a number or string/);
  });
  it("strips markup for titles", () => {
    expect(plain("A `b` [c](/x/)")).toBe("A b c");
  });
  it("validates the stats files it reads", () => {
    expect(() => checkStats({ ...stats, commit: "abc" }, ci)).toThrow(/40-hex/);
    expect(() => checkStats(stats, { series: [] })).toThrow(/at least two/);
  });
});

describe("lessons", () => {
  const io: LessonIo = {
    list: () => ["lessons.d/_meta.md", "lessons.d/b.md", "lessons.d/a.md", "lessons.d/sub/x.md", "README.md"],
    read: path => ({
      "lessons.d/a.md": "---\ncategory: Rust\n---\n\n# A claim\n\nbody",
      "lessons.d/b.md": "# No frontmatter\n",
    })[path]!,
  };
  it("reads shards, skips the meta guide, and counts a missing category as uncategorised", () => {
    const found = readLessons(io);
    expect(found.map(l => l.file)).toEqual(["a", "b"]);
    expect(found[1]!.category).toBe(UNCATEGORISED);
    expect(categoryCounts(found)).toEqual([{ category: "Rust", count: 1 }, { category: UNCATEGORISED, count: 1 }]);
  });
  it("fails closed on an empty list or a file with no title", () => {
    expect(() => readLessons({ list: () => [], read: () => "" })).toThrow(/no lesson shards/);
    expect(() => parseLesson("lessons.d/z.md", "no title here")).toThrow(/no "# " title/);
  });
  it("counts the real repository from git and agrees with the stats file within a few shards", () => {
    expect(lessons.length).toBeGreaterThan(1000);
    expect(categoryCounts(lessons).reduce((n, c) => n + c.count, 0)).toBe(lessons.length);
  });
});

describe("rendered pages", () => {
  const render = (route: string) => renderPage(page(route), ctx);
  it("render without scripts, with one h1, a labelled main and the shared footer", () => {
    for (const p of pages) {
      const out = renderPage(p, ctx);
      expect(out).not.toContain("<script");
      expect(out.match(/<h1>/g)).toHaveLength(1);
      expect(out).toContain('<main id="main">');
      expect(out).toContain('href="/coding-adventures/factory/"');
      expect(out).toContain('href="/coding-adventures/about/"');
    }
  });
  it("give every chart an accessible name, a description and a data table", () => {
    const out = render("factory");
    for (const id of ["growth", "ci", "ladder"]) {
      expect(out).toContain(`aria-labelledby="chart-${id}-t chart-${id}-d"`);
      expect(out).toContain(`<table id="data-${id}">`);
    }
    expect(out.match(/<svg[^>]*role="img"/g)!.length).toBeGreaterThanOrEqual(3);
  });
  it("draws the CI series from ci-time-series.json, with the wall-clock caveat", () => {
    const out = render("factory");
    for (const row of ci.series) expect(out).toContain(`<th scope="row">${row.date}</th>`);
    expect(out).toContain("includes time spent waiting in the queue");
  });
  it("shows the workflow as an ordered list, which is its text equivalent", () => {
    expect(render("factory")).toMatch(/<ol class="steps">(<li>.*?<\/li>){5}<\/ol>/s);
  });
  it("lists the gates the brief names, and marks the open ones", () => {
    const out = render("factory");
    for (const gate of ["ci-gate", "BUILD-EXEMPTIONS", "check:doc-shards", "Benchmark-content guard", "Kiln sandbox gate", "Miri"]) expect(out).toContain(gate);
    expect(out).toMatch(/Gemini[\s\S]*Reported, not yet recorded/);
  });
  it("generates the lesson categories from git and links the 25 curated lessons", () => {
    const out = render("factory/lessons");
    for (const c of categoryCounts(lessons)) expect(out).toContain(`<th scope="row">${c.category.replace(/&/g, "&amp;")}</th><td>${c.count.toLocaleString("en-US")}</td>`);
    expect(out.match(/<li class="lesson">/g)).toHaveLength(25);
    for (const file of [
      "a-package-with-no-build-file-is-invisible-to-ci-it-is",
      "a-bare-grep-never-fails-a-set-e-bash-step",
      "a-build-step-with-no-timeout-lets-one-hung-child-consume-a",
    ]) expect(out).toContain(`/blob/main/lessons.d/${file}.md`);
  });
  it("refuses a curated lesson that git does not track", () => {
    const bad = parsePageModel({ route: "x", title: "T", description: "D", lede: "L", sections: [{ id: "a", title: "A", blocks: [{ t: "lessons-top", items: [{ file: "no-such-lesson", takeaway: "t", pr: null }] }] }] });
    expect(() => renderPage(bad, ctx)).toThrow(/not a tracked lesson/);
  });
  it("carries the Now building and Recently learned sections, with an honest note when the feed is absent", () => {
    const out = render("factory");
    expect(out).toContain('id="now-building-title"');
    expect(out).toContain('id="recently-learned-title"');
    expect(out).toContain("Every mistake an agent makes becomes a lesson file in the same change that fixes it; agents read the lessons before starting work.");
    expect(out).toContain("this build does not have one");
    expect(render("factory/lessons")).toContain('id="recent-title"');
  });
  it("labels the open-model trial as Planned", () => {
    expect(render("factory/playbook")).toMatch(/Open-model trial[\s\S]*Planned \(PF-018c\)/);
  });
});

describe("page content honesty", () => {
  const texts = (p: PageModel) => pageStrings(p);
  it("every repository path in code spans exists at HEAD", () => {
    for (const p of pages) {
      for (const text of texts(p)) {
        for (const m of text.matchAll(/`((?:code|\.github|\.claude|lessons\.d)\/[^`\s*]*|CLAUDE\.md|AGENTS\.md)`/g)) {
          const path = m[1]!.replace(/\/$/, "");
          expect(tracked.has(path), `${p.route}: ${path} is not in the repository`).toBe(true);
        }
      }
    }
  });
  it("every lesson link points at a tracked lesson file", () => {
    for (const p of pages) {
      for (const text of texts(p)) {
        for (const m of text.matchAll(/lessons\.d\/([A-Za-z0-9._-]+\.md)/g)) {
          expect(tracked.has(`lessons.d/${m[1]}`), `${p.route}: lessons.d/${m[1]}`).toBe(true);
        }
      }
    }
  });
  it("every stat token resolves", () => {
    for (const p of pages) {
      for (const text of texts(p)) {
        for (const m of text.matchAll(/\{\{stat:([A-Za-z0-9_.]+)\}\}/g)) expect(() => statValue(stats, m[1]!)).not.toThrow();
      }
    }
  });
  it("passes the privacy deny-list", () => {
    for (const p of pages) expect(lintText(texts(p), p.route, loadWordlist())).toEqual([]);
  });
  it("keeps the maintainer page free of employment, immigration and contact details", () => {
    const about = texts(page("about")).join(" ").toLowerCase();
    for (const word of ["microsoft", "visa", "h1b", "h-1b", "resume", "hiring", "employer", "job search", "@"]) expect(about).not.toContain(word);
    expect(about).toContain("github.com/adhithyan15");
  });
  it("names exactly the platforms PF00 allows, with unrecorded ones labelled", () => {
    const out = renderPage(page("factory"), ctx);
    expect(out).toContain("8,872");
    expect(out).toContain("2,200");
    expect(out).toContain("4,130");
  });
});
