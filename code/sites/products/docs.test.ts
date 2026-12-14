/**
 * docs.test.ts — the documentation-site mechanism (PF-021): the `docs` model,
 * the Markdown pipeline, the generators (against a fixture repository and
 * against the real one) and the page renderer.
 */

import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import type { HeadingNode } from "@coding-adventures/document-ast";
import { describe, expect, it } from "vitest";
import { parseDocs } from "./docs-model.ts";
import { parseSource, plainText, prepareBlocks, renderBlocks, rewriteDestination, selectSections, shiftHeadings, type LinkContext } from "./docs-markdown.ts";
import {
  MANIFEST_RULES, findDependents, findFormePackages, findSites, findSpecs, firstSentence, gitRepoIo, memoryRepoIo,
  routePattern, usageCounts, cliBuilderUsage, formeBuiltWith,
} from "./docs-generators.ts";
import { docsHref, docsRoutes, renderDocs } from "./render-docs.ts";
import { parseProductModel, type ProductModel } from "./model.ts";
import { gitExecutable } from "./claims.ts";
import { fileURLToPath } from "node:url";

const repoRoot = resolve(fileURLToPath(new URL(".", import.meta.url)), "../../..");

// ─── the docs list in a product record ──────────────────────────────────

describe("block nesting", () => {
  it("renders blocks nested past the cap as escaped plain text instead of overflowing the stack", () => {
    const blocks = parseSource("a.md", `${"> ".repeat(60)}ok\n`).children;
    const out = renderBlocks(blocks, { sourcePath: "a.md", pages: new Map() });
    expect(out).toContain("ok");
    const deep = renderBlocks([{ type: "blockquote", children: Array.from({ length: 1 }, () => nest(500, "deep <i>x</i>")) } as never], { sourcePath: "a.md", pages: new Map() });
    expect(deep).toContain("deep");
    expect(deep).not.toContain("<i>x</i>");
  });
});
function nest(depth: number, leaf: string): any {
  let node: any = { type: "paragraph", children: [{ type: "text", value: leaf }] };
  for (let i = 0; i < depth; i++) node = { type: "blockquote", children: [node] };
  return node;
}

describe("docs model", () => {
  const entry = { slug: "overview", title: "Overview", source: "code/specs/a.md" };
  it("accepts a file, a list of parts and a generated page", () => {
    const docs = parseDocs([
      { ...entry, sections: ["## 1. Overview"], description: "d" },
      { slug: "lanes", title: "Lanes", source: [{ path: "code/x/README.md", heading: "Go", sections: ["## Usage"] }, { path: "code/y/README.md" }] },
      { slug: "usage", title: "Usage", source: { generated: "cli-builder-usage" } },
    ], "docs");
    expect(docs.map(d => d.parts.length)).toEqual([1, 2, 0]);
    expect(docs[0]!.parts[0]!.sections).toEqual(["## 1. Overview"]);
    expect(docs[1]!.parts[1]!.heading).toBeNull();
    expect(docs[2]!.generated).toBe("cli-builder-usage");
  });
  it("is fail-closed about shape, slugs, paths and section selectors", () => {
    const bad = (raw: unknown) => () => parseDocs(raw, "docs");
    expect(bad([])).toThrow(/must not be empty/);
    expect(bad([{ ...entry, extra: 1 }])).toThrow(/unknown field/);
    expect(bad([{ slug: "Bad Slug", title: "t", source: "a.md" }])).toThrow(/lowercase/);
    expect(bad([{ slug: "index", title: "t", source: "a.md" }])).toThrow(/reserved/);
    expect(bad([entry, entry])).toThrow(/duplicate docs slug/);
    expect(bad([{ ...entry, source: "../outside.md" }])).toThrow(/\.md file/);
    expect(bad([{ ...entry, source: "/abs/x.md" }])).toThrow(/\.md file/);
    expect(bad([{ ...entry, source: "code/specs/a.txt" }])).toThrow(/\.md file/);
    expect(bad([{ ...entry, sections: ["Overview"] }])).toThrow(/heading line/);
    expect(bad([{ ...entry, sections: [] }])).toThrow(/non-empty/);
    expect(bad([{ slug: "g", title: "t", source: { generated: "x" }, sections: ["## A"] }])).toThrow(/does not apply/);
    expect(bad([{ slug: "g", title: "t", source: [{ path: "a.md" }], sections: ["## A"] }])).toThrow(/each part/);
  });
  it("keeps a product record without docs valid, with an empty list", () => {
    const product = JSON.parse(readFileSync(new URL("./data/kiln.product", import.meta.url), "utf8"));
    expect(parseProductModel(product).docs).toEqual([]);
    expect(() => parseProductModel({ ...product, docs: [] })).toThrow(/must not be empty/);
  });
});

// ─── Markdown → HTML ────────────────────────────────────────────────────

const SPEC = `# Title

Intro line.

## 1. Overview

Text with a [relative link](../specs/other.md#part), a [dir link](code/packages/go/), an
[anchor](#2-details) and an [escape](../../../../etc/passwd) and a [bad](javascript:alert(1)).

### 1.1 Sub

\`\`\`go
fmt.Println("<hi>")
\`\`\`

\`\`\`
plain
\`\`\`

## 2. Details

| a | b |
|---|---|
| 1 | 2 |

<script>alert(1)</script>

![diagram](pic.png)

## 3. Last

done
`;

describe("markdown pipeline", () => {
  const context: LinkContext = { sourcePath: "code/specs/spec.md", pages: new Map() };
  const part = { path: "code/specs/spec.md", heading: null, sections: null } as const;

  it("selects a heading and everything under it, by plain heading text", () => {
    const blocks = parseSource("code/specs/spec.md", SPEC).children;
    const picked = selectSections(blocks, ["## 1. Overview"], "spec.md");
    expect(picked.filter(b => b.type === "heading").map(b => plainText((b as HeadingNode).children))).toEqual(["1. Overview", "1.1 Sub"]);
    expect(picked.some(b => b.type === "heading" && b.level === 2 && plainText(b.children) === "2. Details")).toBe(false);
    expect(selectSections(blocks, null, "spec.md")[0]!.type).not.toBe("heading"); // the title is dropped
  });
  it("fails loudly when a named heading is gone", () => {
    expect(() => selectSections(parseSource("a.md", SPEC).children, ["## 9. Missing"], "a.md")).toThrow(/no heading "## 9\. Missing"/);
  });
  it("re-levels headings so the selection starts where the page needs it", () => {
    const blocks = selectSections(parseSource("a.md", SPEC).children, ["## 1. Overview"], "a.md");
    const levels = shiftHeadings(blocks, 2, 3).filter(b => b.type === "heading").map(b => (b as { level: number }).level);
    expect(levels).toEqual([3, 4]);
  });
  it("gives every heading a stable, page-unique id", () => {
    const used = new Set<string>();
    const a = prepareBlocks({ ...part, sections: null }, "# T\n\n## Usage\n\n## Usage\n", 2, used, null);
    expect(a.headings.map(h => h.id)).toEqual(["usage", "usage-1"]);
    const b = prepareBlocks({ ...part, sections: null }, "# T\n\n## Usage\n", 3, used, "go");
    expect(b.headings.map(h => h.id)).toEqual(["go-usage"]);
    expect(prepareBlocks({ ...part, sections: null }, "# T\n\n## Usage\n", 2, new Set(), null).headings[0]!.id).toBe("usage");
  });
  it("rewrites repository-relative links to GitHub and drops what has nowhere safe to go", () => {
    expect(rewriteDestination("../specs/other.md#part", context)).toBe("https://github.com/adhithyan15/coding-adventures/blob/main/code/specs/other.md#part");
    expect(rewriteDestination("code/packages/go/", context)).toBe("https://github.com/adhithyan15/coding-adventures/tree/main/code/specs/code/packages/go");
    expect(rewriteDestination("/code/packages/go/", context)).toBe("https://github.com/adhithyan15/coding-adventures/tree/main/code/packages/go");
    expect(rewriteDestination("https://example.com/x", context)).toBe("https://example.com/x");
    expect(rewriteDestination("../../../../etc/passwd", context)).toBeNull();
    expect(rewriteDestination("javascript:alert(1)", context)).toBeNull();
    expect(rewriteDestination("//evil.example/x", context)).toBeNull();
    expect(rewriteDestination("file:///etc/passwd", context)).toBeNull();
  });
  it("resolves links to another docs page internally, but only when the anchor exists there", () => {
    const pages: LinkContext["pages"] = new Map([["code/specs/other.md", [{ href: "/coding-adventures/products/x/docs/other/", ids: new Set(["part"]) }]]]);
    const ctx = { sourcePath: "code/specs/spec.md", pages };
    expect(rewriteDestination("other.md#part", ctx)).toBe("/coding-adventures/products/x/docs/other/#part");
    expect(rewriteDestination("other.md", ctx)).toBe("/coding-adventures/products/x/docs/other/");
    expect(rewriteDestination("other.md#missing", ctx)).toBe("https://github.com/adhithyan15/coding-adventures/blob/main/code/specs/other.md#missing");
  });
  it("renders anchors, labelled code, scrollable tables, and no script, image or raw HTML", () => {
    const prepared = prepareBlocks(part, SPEC, 2, new Set(), null);
    const out = renderBlocks(prepared.blocks, context);
    expect(out).toContain('<h2 id="1-overview">1. Overview <a class="anchor" href="#1-overview"');
    expect(out).toContain('<h3 id="11-sub">');
    expect(out).toContain('<figcaption>go</figcaption><pre tabindex="0" role="region" aria-label="go code sample, scrolls horizontally"><code class="language-go">fmt.Println("&lt;hi&gt;")');
    expect(out).toContain("<figcaption>text</figcaption>");
    expect(out).toContain('<div class="table-scroll" role="region" aria-label="Table 1" tabindex="0"><table>');
    expect(out).not.toMatch(/<script|<img|javascript:/);
    expect(out).toContain("diagram"); // the image survives as its alt text
    expect(out).toContain('href="https://github.com/adhithyan15/coding-adventures/blob/main/code/specs/other.md#part"');
    expect(out).toContain("and an escape and a bad.");   // the escaping and unsafe links keep their text, lose their link
    expect(out).not.toContain("etc/passwd");
    expect(renderBlocks(prepared.blocks, context)).toBe(out);   // deterministic
  });
  it("binds qualified grammar spans through the shared safe renderer", () => {
    const source = '```ts\nconst value = "<ok>";\n```\n';
    const out = renderBlocks(parseSource("code.md", source).children, { sourcePath: "code.md", pages: new Map() });
    expect(out).toContain('<figcaption>ts</figcaption><pre tabindex="0" role="region" aria-label="ts code sample, scrolls horizontally"><code class="language-ts"><span class="syntax-keyword">const</span>');
    expect(out).toContain('<span class="syntax-string">&quot;&lt;ok&gt;&quot;</span>');
    expect(out).not.toContain("<script>");
    expect(out).toContain('tabindex="0" role="region"');
  });
});

// ─── generators, against a fixture repository ──────────────────────────

const SPEC_JSON = JSON.stringify({ cli_builder_spec_version: "1.0", name: "tool", description: "d" });
const fixture = memoryRepoIo({
  // dependents: one genuine dependency per manifest type, plus things that must NOT count.
  "code/programs/go/alpha/go.mod": "module x\nrequire github.com/adhithyan15/coding-adventures/code/packages/go/cli-builder v0.0.0\n",
  "code/programs/rust/beta/Cargo.toml": "[dependencies]\ncli-builder = { path = \"../../../packages/rust/cli-builder\" }\n",
  "code/programs/rust/gamma/Cargo.toml": "[package]\ndescription = \"uses cli-builder\"\n# cli-builder = { path = \"x\" }\n",
  "code/packages/rust/Cargo.toml": "[workspace]\nmembers = [\n  \"cli-builder\",\n]\n",
  "code/packages/rust/cli-builder/Cargo.toml": "[package]\nname = \"cli-builder\"\n",
  "code/programs/typescript/delta/package.json": JSON.stringify({ dependencies: { "@coding-adventures/cli-builder": "file:x" } }),
  "code/programs/typescript/eps/package.json": JSON.stringify({ description: "a cli-builder demo", dependencies: {} }),
  "code/packages/python/zeta/pyproject.toml": "dependencies = [\n  \"coding-adventures-cli-builder>=0.1\",\n]\n",
  "code/programs/ruby/eta/Gemfile": "gem \"coding_adventures_cli_builder\", path: \"x\"\n",
  "code/programs/ruby/eta/eta.gemspec": "spec.add_dependency \"coding_adventures_cli_builder\", \"~> 0.1\"\n",
  "code/programs/csharp/theta/theta.csproj": "<ProjectReference Include=\"../../../packages/csharp/cli-builder/X.csproj\" />\n",
  // specs
  "code/programs/go/alpha/alpha.json": SPEC_JSON,
  "code/programs/go/alpha/other.json": JSON.stringify({ cli_builder_spec_version: "1.0", name: "other" }),
  "code/programs/rust/beta/beta.json": SPEC_JSON,
  "code/specs/loose.json": SPEC_JSON,
  "code/programs/go/alpha/fixture.json": JSON.stringify({ wrapper: { cli_builder_spec_version: "1.0", name: "nested" } }),
  "code/programs/go/alpha/nameless.json": JSON.stringify({ cli_builder_spec_version: "1.0" }),
  "code/programs/go/alpha/broken.json": "{ \"cli_builder_spec_version\": ",
  // sites and packages
  "code/sites/blog/forme.config.ts": "{ routeTemplate: \"/blog/{slug}.html\" }",
  "code/sites/blog/package.json": JSON.stringify({ description: "The blog." }),
  "code/sites/blog/deploy.github-pages.json": JSON.stringify({ deploymentOwner: "blog" }),
  "code/sites/data/portfolio-stats.json": "{}",
  "code/packages/typescript/forme-stage/README.md": "# @x/forme-stage\n\n> The heart of the kernel, e.g. the contract. More text.\n\n## Two\n",
  "code/packages/typescript/forme-cli/README.md": "# forme-cli\n\n![badge](x.svg)\n\nThe product command driver for Forme. It loads configs.\n",
  "code/packages/typescript/not-forme/README.md": "# other\n\nNo.\n",
});

describe("CLI Builder usage generator", () => {
  it("counts a manifest only for a real dependency line, once per project, never CLI Builder's own lanes", () => {
    const found = findDependents(fixture);
    expect(found.map(d => `${d.language}/${d.name}`)).toEqual(["csharp/theta", "go/alpha", "python/zeta", "ruby/eta", "rust/beta", "typescript/delta"]);
    expect(found.find(d => d.name === "eta")!.manifests).toEqual(["code/programs/ruby/eta/Gemfile", "code/programs/ruby/eta/eta.gemspec"]);
    expect(found.find(d => d.name === "zeta")!.kind).toBe("package");
  });
  it("covers a rule for every manifest type it claims to search", () => {
    expect(new Set(MANIFEST_RULES.map(r => r.glob)).size).toBe(MANIFEST_RULES.length);
  });
  it("recognises a spec by its top-level identifying fields, and reports the rest as rejected", () => {
    const scan = findSpecs(fixture);
    expect(scan.specs.map(s => s.path)).toEqual([
      "code/programs/go/alpha/alpha.json", "code/programs/go/alpha/other.json", "code/programs/rust/beta/beta.json", "code/specs/loose.json",
    ].sort((a, b) => {
      const lang = (p: string) => (/^code\/programs\/([^/]+)/.exec(p)?.[1] ?? "shared");
      return lang(a).localeCompare(lang(b)) || a.localeCompare(b);
    }));
    expect(scan.specs.find(s => s.path === "code/specs/loose.json")).toMatchObject({ language: "shared", owner: "code/specs" });
    expect(scan.rejected).toEqual(["code/programs/go/alpha/broken.json", "code/programs/go/alpha/fixture.json", "code/programs/go/alpha/nameless.json"]);
  });
  it("renders counts that are computed, grouped by language, with a link for every item", () => {
    const counts = usageCounts(findDependents(fixture), findSpecs(fixture));
    expect(counts).toEqual({ dependents: 6, programs: 5, packages: 1, languages: 6, specs: 4 });
    const page = cliBuilderUsage({ io: fixture, inventory: { routes: [], docs: [] } });
    expect(page.html).toContain("6 projects (5 programs and 1 packages) in 6 languages");
    expect(page.html).toContain('href="https://github.com/adhithyan15/coding-adventures/blob/main/code/programs/go/alpha/alpha.json"');
    expect(page.html).toContain('href="https://github.com/adhithyan15/coding-adventures/tree/main/code/programs/go/alpha"');
    expect(page.headings.map(h => h.id)).toContain("specs-go");
    expect(page.html).not.toContain("<script");
  });
});

describe("Built with Forme generator", () => {
  it("takes a package's role from the first prose sentence of its README", () => {
    expect(firstSentence("# t\n\n![b](x)\n\nFirst sentence. Second.\n")).toBe("First sentence.");
    expect(firstSentence("# t\n\n> Quoted, e.g. this. Next.\n")).toBe("Quoted, e.g. this.");
    expect(firstSentence("# t\n\n```\ncode\n```\n\nAfter fence without a stop\n")).toBe("After fence without a stop");
    expect(firstSentence("# t\n")).toBe("");
  });
  it("lists forme-* packages and sites that have a Forme config, and nothing else", () => {
    expect(findFormePackages(fixture).map(p => [p.name, p.role])).toEqual([
      ["forme-cli", "The product command driver for Forme."],
      ["forme-stage", "The heart of the kernel, e.g. the contract."],
    ]);
    expect(findSites(fixture).map(s => [s.name, s.routeTemplates, s.owner])).toEqual([["blog", ["/blog/{slug}.html"], "blog"]]);
  });
  it("groups this site's routes by pattern", () => {
    expect(routePattern("/products/kiln/index.html")).toBe("/products/<product>/");
    expect(routePattern("/products/kiln/docs/index.html")).toBe("/products/<product>/docs/");
    expect(routePattern("/products/kiln/docs/a/index.html")).toBe("/products/<product>/docs/<page>/");
    expect(routePattern("/products/wayback/gate-level/index.html")).toBe("/products/wayback/gate-level/");
    expect(routePattern("/products/build-report.json")).toBe("/products/build-report.json");
    expect(routePattern("/about/index.html")).toBe("/about/");
    const page = formeBuiltWith({ io: fixture, inventory: { routes: ["/about/index.html"], docs: [{ product: "p", name: "P", pages: [{ slug: "a", title: "A" }] }] } });
    expect(page.html).toContain("/products/p/docs/");
    expect(page.html).toContain("build-report/");
  });
  it("refuses a deploymentOwner that is not a plain slug", () => {
    const io = memoryRepoIo({
      "code/sites/x/forme.config.ts": "export default {}",
      "code/sites/x/deploy.github-pages.json": JSON.stringify({ deploymentOwner: 'x"><script>' }),
    });
    expect(() => findSites(io)).toThrow(/deploymentOwner/);
  });
});

describe("generators against the real repository", () => {
  const io = gitRepoIo(repoRoot);
  it("counts the CLI spec files exactly as git does", () => {
    // The oracle greps the WHOLE repository, not findSpecs' SPEC_PATHSPECS: if a
    // spec ever lands outside those trees, the counts differ and this fails.
    const grepped = execFileSync(gitExecutable(), ["grep", "-l", "-F", '"cli_builder_spec_version"', "--", ":(glob)**/*.json"], { cwd: repoRoot, encoding: "utf8", maxBuffer: 1 << 28 }).split("\n").filter(Boolean);
    const scan = findSpecs(io);
    expect(scan.specs.length + scan.rejected.length).toBe(grepped.length);
    expect(scan.specs.length).toBeGreaterThan(300);
    // The CLI Builder spec names the identifying fields; every counted file has them.
    for (const spec of scan.specs.slice(0, 20)) {
      const raw = JSON.parse(readFileSync(resolve(repoRoot, spec.path), "utf8"));
      expect(typeof raw.cli_builder_spec_version).toBe("string");
    }
  }, 120_000);
  it("finds the known dependents (programs and packages) and no CLI Builder lane", () => {
    const found = findDependents(io).map(d => d.dir);
    for (const known of ["code/programs/go/unix-tools", "code/programs/rust/closurec", "code/programs/typescript/cowsay", "code/packages/typescript/forme-cli"]) {
      expect(found).toContain(known);
    }
    expect(found.some(dir => /\/cli[-_]builder$/.test(dir))).toBe(false);
  }, 120_000);
  it("lists every forme-* package that git tracks", () => {
    const tracked = execFileSync(gitExecutable(), ["ls-files", "code/packages/typescript"], { cwd: repoRoot, encoding: "utf8", maxBuffer: 1 << 28 })
      .split("\n").filter(p => /^code\/packages\/typescript\/forme-[^/]+\/README\.md$/.test(p));
    const packages = findFormePackages(io);
    expect(packages.length).toBe(tracked.length);
    expect(packages.filter(p => p.role === "")).toEqual([]);
  });
});

// ─── the page renderer ──────────────────────────────────────────────────

const product = (docs: unknown): ProductModel => parseProductModel({
  ...JSON.parse(readFileSync(new URL("./data/kiln.product", import.meta.url), "utf8")), docs,
});

describe("docs pages", () => {
  const io = memoryRepoIo({
    "code/specs/a.md": "# A\n\n## One\n\nSee [b](b.md#two) and [gone](b.md#nope).\n\n```rust\nfn main() {}\n```\n\n### Deeper\n\nx\n\n## Skipped\n\ny\n",
    "code/specs/b.md": "# B\n\n## Two\n\nSee [a](a.md#one).\n",
  });
  const kiln = product([
    { slug: "first", title: "First", description: "The first page.", source: "code/specs/a.md", sections: ["## One"] },
    { slug: "second", title: "Second", source: [{ path: "code/specs/b.md", heading: "Part B", sections: ["## Two"] }] },
  ]);
  const pages = renderDocs([kiln], io, { routes: [], docs: [] }, "");
  const byRoute = (route: string) => pages.find(p => p.route === route)!.html;
  const first = byRoute("/products/kiln/docs/first/index.html");
  const second = byRoute("/products/kiln/docs/second/index.html");

  it("emits an index and one page per entry", () => {
    expect(pages.map(p => p.route)).toEqual(docsRoutes([kiln]));
    expect(docsHref("kiln", "first")).toBe("/coding-adventures/products/kiln/docs/first/");
    expect(byRoute("/products/kiln/docs/index.html")).toContain("Start with");
  });
  it("has a sidebar with the current page marked, previous/next links and a table of contents", () => {
    expect(first).toContain('<nav class="docs-nav" aria-label="Kiln documentation">');
    expect(first).toContain('href="/coding-adventures/products/kiln/docs/first/" aria-current="page"');
    expect(first).toContain('rel="next" href="/coding-adventures/products/kiln/docs/second/"');
    expect(first).toContain('rel="prev" href="/coding-adventures/products/kiln/docs/"');
    expect(second).toContain('rel="prev" href="/coding-adventures/products/kiln/docs/first/"');
    expect(second).not.toContain('rel="next"');
    expect(first).toContain('<nav class="doc-toc" aria-label="On this page">');
    expect(first).toContain('<li class="toc-2"><a href="#one">One</a></li>');
    expect(first).toContain('<li class="toc-3"><a href="#deeper">Deeper</a></li>');
  });
  it("renders only the selected sections, labelled code, and a source line with the GitHub link", () => {
    expect(first).not.toContain("Skipped");
    expect(first).toContain("<figcaption>rust</figcaption>");
    expect(first).toContain('Rendered from <code>code/specs/a.md</code> (selected sections)');
    expect(first).toContain('href="https://github.com/adhithyan15/coding-adventures/blob/main/code/specs/a.md"');
  });
  it("links between docs pages internally, falling back to GitHub when the anchor is not on the page", () => {
    expect(first).toContain('href="https://github.com/adhithyan15/coding-adventures/blob/main/code/specs/b.md#two"');
    expect(first).toContain('href="https://github.com/adhithyan15/coding-adventures/blob/main/code/specs/b.md#nope"');
    // A part with a heading prefixes its ids, so b.md's "two" is "part-b-two" on its page and the bare #two is not an anchor there.
    expect(second).toContain('<h2 id="part-b">Part B');
    expect(second).toContain('<h3 id="part-b-two">Two');
    expect(second).not.toContain("blob/main/code/specs/a.md#one");
    expect(second).toContain('href="/coding-adventures/products/kiln/docs/first/#one"');
  });
  it("ships no script, no inline handler and no remote resource, and is deterministic", () => {
    for (const page of pages) {
      expect(page.html).not.toContain("<script");
      expect(page.html).not.toMatch(/\son[a-z]+=/);
      expect(page.html).not.toMatch(/<(?:img|iframe|object)\b/);
      // The only links are the inline data: favicon (no request) and the canonical URL.
      const links = page.html.match(/<link\b[^>]*>/g)!;
      expect(links).toHaveLength(2);
      expect(links[0]).toMatch(/^<link rel="icon" href="data:image\/svg\+xml,%3Csvg [^"<>]*%3C\/svg%3E">$/);
      expect(links[1]).toBe('<link rel="canonical" href="' + page.canonicalUrl + '">');
    }
    expect(renderDocs([kiln], io, { routes: [], docs: [] }, "").map(p => p.html)).toEqual(pages.map(p => p.html));
  });
  it("names the file when a source is missing or a heading is gone", () => {
    const missing = product([{ slug: "m", title: "M", source: "code/specs/none.md" }]);
    expect(() => renderDocs([missing], io, { routes: [], docs: [] }, "")).toThrow(/code\/specs\/none\.md, which is not a tracked file/);
    const gone = product([{ slug: "g", title: "G", source: "code/specs/a.md", sections: ["## Nope"] }]);
    expect(() => renderDocs([gone], io, { routes: [], docs: [] }, "")).toThrow(/no heading "## Nope"/);
    const unknown = product([{ slug: "u", title: "U", source: { generated: "nope" } }]);
    expect(() => renderDocs([unknown], io, { routes: [], docs: [] }, "")).toThrow(/unknown generator/);
  });
});

describe("docs layout CSS", () => {
  const css = readFileSync(new URL("./products.css", import.meta.url), "utf8");
  it("keeps the one-column layout from growing past a 360px viewport", () => {
    // Without an explicit minmax(0, 1fr) track the grid column sizes to the widest code block or table
    // (measured: a 360px page overflowed to the right), so the rule is pinned.
    expect(css).toMatch(/\.docs \{[^}]*grid-template-columns: minmax\(0, 1fr\)/);
    expect(css).toMatch(/\.doc \{[^}]*min-width: 0/);
    expect(css).toMatch(/\.table-scroll \{[^}]*overflow-x: auto/);
    expect(css).toMatch(/@media \(min-width: 56rem\) \{\s*\.docs \{ grid-template-columns: 15rem minmax\(0, 1fr\)/);
  });
});
