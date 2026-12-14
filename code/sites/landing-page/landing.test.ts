import { readFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { describe, expect, it } from "vitest";
import { buildEvidence, fillTokens, formatCount, parseStats } from "./evidence.ts";
import { lineAnchor, parseLandingModel } from "./model.ts";
import { compactMarkup, minifyCss, renderDocument } from "./render-landing.ts";

const stats = JSON.parse(await readFile(new URL("../data/portfolio-stats.json", import.meta.url), "utf8"));
const evidence = buildEvidence(parseStats(stats));
const fixture = JSON.parse(await readFile(new URL("./data/index.landing", import.meta.url), "utf8"));

describe("landing model", () => {
  it("validates the complete declarative source", () => {
    const model = parseLandingModel(fixture);
    expect(model.paths).toHaveLength(4);
    expect(model.doors).toHaveLength(3);
    expect(model.lines.items).toHaveLength(7);
    expect(model.demos.items).toHaveLength(5);
    expect(model.wayback.items).toHaveLength(6);
    expect(model.labs).toHaveLength(17);
    expect(model.forme.pipeline).toHaveLength(6);
    expect(model.site.ogImage).toBe("assets/og.jpg");
  });

  it("rejects unsafe links and asset paths", () => {
    expect(() => parseLandingModel({
      ...fixture,
      site: { ...fixture.site, ogImage: "../og.jpg" },
    })).toThrow(/portable relative path/);
    expect(() => parseLandingModel({
      ...fixture,
      labs: [{ ...fixture.labs[0], href: "javascript:alert(1)" }],
    })).toThrow(/root-relative path/);
    expect(() => parseLandingModel({
      ...fixture,
      labs: [{ ...fixture.labs[0], href: "//example.com/escape" }],
    })).toThrow(/root-relative path/);
  });
});

describe("landing renderer", () => {
  it("produces the approved semantic surface without client JavaScript", () => {
    const model = parseLandingModel(fixture);
    const output = renderDocument(model, "forme-asset:preview", "body { color: #15231f; }", evidence);
    expect(output).toContain('<meta name="generator" content="Forme">');
    expect(output).toContain('class="lab-card featured"');
    expect(output).toContain('id="forme"');
    expect(output).toContain("forme-asset:preview");
    expect(output).not.toContain("<script");
    expect(output.match(/class="lab-card/g)).toHaveLength(17);
  });

  it("keeps every existing anchor and links the three doors", () => {
    const output = renderDocument(parseLandingModel(fixture), "forme-asset:preview", "", evidence);
    for (const id of ["main", "paths", "labs", "forme"]) expect(output).toContain(`id="${id}"`);
    expect(output).toContain('href="/coding-adventures/products/"');
    expect(output).toContain('href="/coding-adventures/factory/"');
    expect(output).toContain('class="door" href="#paths"');
    expect(output.match(/<h1>/g)).toHaveLength(1);
  });

  it("renders the strip values exactly as the stats JSON says", () => {
    const output = renderDocument(parseLandingModel(fixture), "forme-asset:preview", "", evidence);
    const expected = [
      [stats.commitsOnMain, "Commits on main"],
      [stats.hostLanguageLanes.count, "Host-language lanes"],
      [stats.counts.packages, "Packages"],
      [stats.counts.specs, "Specs"],
      [stats.counts.lessonShards, "Lessons"],
      [stats.counts.requiredCapabilitiesFiles, "Capability manifests"],
    ] as const;
    expect(evidence.items).toEqual(expected.map(([value, label]) => ({ value: formatCount(value), label })));
    for (const [value, label] of expected) {
      expect(output).toContain(`<strong>${value.toLocaleString("en-US")}</strong><span>${label}</span>`);
    }
    expect(output).toContain(`<code>${stats.commit.slice(0, 11)}</code>`);
    expect(output).toContain(`datetime="${stats.commitDate}"`);
    expect(output).toContain(`Updated ${stats.commitDate}`);
    expect(output).toContain(`in ${stats.hostLanguageLanes.count} languages`);
    expect(output).toContain(`${stats.counts.packages.toLocaleString("en-US")} packages`);
  });

  it("states no repository count the stats file does not own", () => {
    expect(JSON.stringify(fixture)).not.toMatch(/5,273|1,856|"updated"/);
    expect(fixture.snapshot).toBeUndefined();
  });
});

describe("header navigation (PF02)", () => {
  const output = renderDocument(parseLandingModel(fixture), "forme-asset:preview", "", evidence);

  it("offers every link in a CSS-only disclosure as well as inline, so no link is unreachable on a phone", () => {
    expect(output).toContain('<details class="nav-menu"><summary>Menu</summary>');
    expect(output.match(/<nav class="site-nav/g)).toHaveLength(2);
    const inline = output.match(/<nav class="site-nav nav-wide"[\s\S]*?<\/nav>/)![0];
    const panel = output.match(/<details class="nav-menu">[\s\S]*?<\/details>/)![0];
    const hrefs = (markup: string) => [...markup.matchAll(/<a [^>]*href="([^"]+)"/g)].map(match => match[1]);
    expect(hrefs(panel)).toEqual(hrefs(inline));
    expect(hrefs(panel)).toContain("/coding-adventures/products/");
    expect(hrefs(panel)).toContain("#forme");
    expect(output).not.toContain("<script");
  });

  it("leaves the home link to the brand mark", () => {
    expect(output).not.toContain('aria-current="page"');
    expect(output).toContain('<a class="brand" href="/coding-adventures/"');
  });

  it("never splits a label and never hides the links at narrow widths", () => {
    const css = readFileSync(new URL("./landing.css", import.meta.url), "utf8");
    expect(css).toMatch(/\.site-nav a \{[^}]*white-space: nowrap/);
    expect(css).not.toMatch(/\.site-nav a:not\(\.github-link\)\s*\{\s*display:\s*none/);
    // PF02a measures every element, including a closed disclosure's links, so
    // the closed panel must take no layout box at all.
    expect(css).toMatch(/\.nav-menu:not\(\[open\]\) \.nav-pop \{ display: none; \}/);
  });
});

describe("document polish", () => {
  const output = renderDocument(parseLandingModel(fixture), "forme-asset:preview", "", evidence);

  it("carries an inline SVG favicon, light and dark theme colours", () => {
    expect(output).toMatch(/<link rel="icon" href="data:image\/svg\+xml,%3Csvg[^"]*CA%3C\/text%3E%3C\/svg%3E/);
    expect(output).toContain('<meta name="theme-color" content="#f3efe5" media="(prefers-color-scheme: light)">');
    expect(output).toContain('<meta name="theme-color" content="#101b18" media="(prefers-color-scheme: dark)">');
  });

  it("opts into cross-document view transitions", () => {
    const css = readFileSync(new URL("./landing.css", import.meta.url), "utf8");
    expect(css).toContain("@media (prefers-reduced-motion: no-preference) { @view-transition { navigation: auto; } }");
    expect(minifyCss(css)).toContain("@media (prefers-reduced-motion:no-preference){@view-transition{navigation:auto}}");
  });
});

describe("wayback machine", () => {
  it("links the six rebuilds and the full collection, without repeating the demos", () => {
    const model = parseLandingModel(fixture);
    const output = renderDocument(model, "forme-asset:preview", "", evidence);
    expect(output).toContain('id="wayback"');
    expect(model.wayback.items.map(item => item.href)).toEqual([
      "/coding-adventures/eniac/",
      "/coding-adventures/busicom/",
      "/coding-adventures/arm1-web/",
      "/coding-adventures/visicalc/",
      "/coding-adventures/macsyma/",
      "/coding-adventures/unix-history/",
    ]);
    for (const item of model.wayback.items) expect(output).toContain(`href="${item.href}"`);
    expect(output).toContain('href="/coding-adventures/products/wayback/"');
    const demoHrefs = new Set(model.demos.items.map(item => item.href));
    for (const item of model.wayback.items) expect(demoHrefs.has(item.href)).toBe(false);
    expect(output.indexOf('id="demos"')).toBeLessThan(output.indexOf('id="wayback"'));
    expect(output.indexOf('id="wayback"')).toBeLessThan(output.indexOf('id="paths"'));
  });
});

describe("product lines", () => {
  it("link to the anchors the products site generates", () => {
    const anchors = parseLandingModel(fixture).lines.items.map(line => lineAnchor(line.name));
    expect(anchors).toEqual([
      "line-developer-infrastructure",
      "line-trust-security",
      "line-languages-compilers",
      "line-interfaces-apps",
      "line-systems-data",
      "line-machines",
      "line-learn",
    ]);
    const output = renderDocument(parseLandingModel(fixture), "forme-asset:preview", "", evidence);
    for (const anchor of anchors) expect(output).toContain(`href="/coding-adventures/products/#${anchor}"`);
  });

  it("require three to five flagships per line", () => {
    expect(() => parseLandingModel({
      ...fixture,
      lines: { ...fixture.lines, items: [{ ...fixture.lines.items[0], flagships: ["a", "b"] }] },
    })).toThrow(/3 to 5 names/);
  });
});

describe("evidence helpers", () => {
  it("rejects malformed stats and unknown tokens", () => {
    expect(() => parseStats({ ...stats, commit: "abc" })).toThrow(/40-character/);
    expect(() => parseStats({ ...stats, commitsOnMain: "many" })).toThrow(/commitsOnMain/);
    expect(() => fillTokens("{nope}", evidence.tokens)).toThrow(/unknown token/);
    expect(fillTokens("{lanes} lanes", evidence.tokens)).toBe(`${stats.hostLanguageLanes.count} lanes`);
  });
});

describe("first-paint byte budget", () => {
  it("minifies CSS without touching strings or descendant combinators", () => {
    const out = minifyCss('/* c */ a  b { content: "x  y"; margin: 0 auto; --long-name: 1; color: var(--long-name); }');
    expect(out).toBe('a b{content:"x  y";margin:0 auto;--a:1;color:var(--a)}');
  });

  it("shortens bare decimals only, never inside strings, names or longer numbers", () => {
    expect(minifyCss('a { margin: 0.5rem 10.5px 0 -0.25em; content: "0.5"; }')).toBe('a{margin:.5rem 10.5px 0 -0.25em;content:"0.5"}');
    expect(minifyCss(".v0.5 { top: 0 }")).toBe(".v0.5{top:0}");
  });

  it("never renames a BEM class modifier as if it were a custom property", () => {
    expect(minifyCss(".card--featured { --tone: 1; color: var(--tone); }")).toBe(".card--featured{--a:1;color:var(--a)}");
  });

  it("drops the generator comment and template indentation", () => {
    expect(compactMarkup("<a>\n  <!-- x -->\n  <b>t</b>\n</a>")).toBe("<a>\n<b>t</b>\n</a>");
    expect(compactMarkup("<a><!-<!--x-->-y--><b>t</b></a>")).toBe("<a><b>t</b></a>");
  });
});
