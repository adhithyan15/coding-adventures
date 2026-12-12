/**
 * MD05 on the products site: Mermaid fences become `<img>` figures from a
 * committed envelope cache, and anything undrawable is shown as source with a
 * visible note, never as a broken image.
 */

import { sourceSha256, type DiagramFigure } from "@coding-adventures/mermaid-diagram-image";
import { readFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { DIAGRAM_CACHE_DIR, cachedEnvelopes, createSiteDiagrams, diagramAssetRoutes, diagramRoute, envelopePath } from "./diagrams.ts";
import { diagramFigure, parseSource, prepareBlocks, renderBlocks, validateDiagramFigureMarkup, MAX_VISIBLE_RELATIONS } from "./docs-markdown.ts";
import { gitRepoIo, memoryRepoIo } from "./docs-generators.ts";
import { parseProductModel } from "./model.ts";
import { diagramRoutes, renderDocs } from "./render-docs.ts";
import { mermaidFences } from "./refresh-diagrams.ts";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "../../..");
const cliBuilderFixture = (name: string, ext: string) =>
  readFileSync(resolve(repoRoot, "code/packages/typescript/mermaid-diagram-image/tests/fixtures", `${name}.${ext}`), "utf8");

const SOURCE = cliBuilderFixture("state", "mmd");
const image = (over: Partial<Extract<DiagramFigure, { kind: "image" }>> = {}): Extract<DiagramFigure, { kind: "image" }> => ({
  kind: "image", src: "/coding-adventures/products/diagrams/abc.svg", width: 300, height: 200, alt: "State lifecycle",
  description: "Idle transitions to Busy, then Busy transitions to Done.", relations: ["Idle to Busy (start)", "Busy to Done (finish)"], title: "State lifecycle", dense: false, family: "state", ...over,
});

describe("diagramFigure", () => {
  it("keeps figure titles and full-size links at readable caption size", () => {
    const css = readFileSync(new URL("./products.css", import.meta.url), "utf8");
    const captionRule = css.match(/^figure\.diagram figcaption\s*\{([^}]*)\}/m);
    expect(captionRule?.[1]).toMatch(/font-size:\s*1rem/);
  });

  it("renders an accessible figure: img with alt and intrinsic size, caption, relations as text, source in details", () => {
    const out = diagramFigure(image(), SOURCE, "p0-diagram-1");
    expect(out).toContain('<figure class="diagram" aria-labelledby="p0-diagram-1-title" aria-describedby="p0-diagram-1-description">');
    expect(out).toContain('<img src="/coding-adventures/products/diagrams/abc.svg" alt="State lifecycle" width="300" height="200" loading="lazy" decoding="async">');
    expect(out).toContain('<span class="diagram-title" id="p0-diagram-1-title">State lifecycle</span>');
    expect(out).toContain('<p class="diagram-description" id="p0-diagram-1-description">Idle transitions to Busy, then Busy transitions to Done.</p>');
    expect(out).toContain("<li>Idle to Busy (start)</li>");
    expect(out).toContain('<details class="diagram-source"><summary>Mermaid source</summary>');
    expect(out).not.toContain("diagram-scroll");
    expect(out).not.toContain("<script");
  });

  it("escapes everything that came from the diagram", () => {
    const out = diagramFigure(image({ alt: 'A "x" <b>', relations: ["<script>alert(1)</script> to \"q\""] }), "a --> b <script>", "i");
    expect(out).not.toContain("<script>");
    expect(out).not.toContain("<b>");
    expect(out).toContain("&lt;script&gt;alert(1)&lt;/script&gt; to \"q\"");
    expect(out).toContain("a --&gt; b &lt;script&gt;");
  });

  it("keeps hostile authored title and description as escaped text", () => {
    const out = diagramFigure(image({
      title: '<img src=x onerror="run()">',
      alt: '<img src=x onerror="run()">',
      description: "javascript: & <script>alert(1)</script>",
    }), SOURCE, "hostile");
    expect(out).not.toContain('<img src=x');
    expect(out).not.toContain("<script>");
    expect(out).toContain("&lt;img src=x onerror=\"run()\"&gt;");
    expect(out).toContain("javascript: &amp; &lt;script&gt;alert(1)&lt;/script&gt;");
  });

  it("puts a wide drawing in a labelled, focusable scroll region with instructions and a full-size link", () => {
    const out = diagramFigure(image({ dense: true, width: 1200 }), SOURCE, "i");
    expect(out).toContain('class="diagram-frame diagram-scroll" role="region" tabindex="0" aria-labelledby="i-title" aria-describedby="i-hint"');
    expect(out).not.toContain("diagram-natural");
    expect(diagramFigure(image({ dense: true, width: 688 }), SOURCE, "i")).not.toContain("diagram-natural");
    expect(out).toContain("Scroll sideways inside the frame");
    expect(out).toContain('<a href="/coding-adventures/products/diagrams/abc.svg">open the full-size image</a>');
  });

  it("keeps long relationship lists in the DOM, collapsed in a native details", () => {
    const many = Array.from({ length: MAX_VISIBLE_RELATIONS + 1 }, (_, i) => `n${i} to n${i + 1}`);
    const out = diagramFigure(image({ relations: many, family: "flowchart" }), SOURCE, "i");
    expect(out).toContain(`<details id="i-relationships" class="diagram-relations"><summary>Relationships in this diagram (${many.length})</summary>`);
    expect(out).toContain("<li>n12 to n13</li>");
    const atLimit = diagramFigure(image({ relations: many.slice(0, MAX_VISIBLE_RELATIONS) }), SOURCE, "i");
    expect(atLimit).toContain('class="diagram-relations"');
  });

  it("fails its release check on broken IDs, missing alt, incomplete relations or inaccessible scrolling", () => {
    const figure = image({ dense: true });
    const markup = diagramFigure(figure, SOURCE, "i");
    expect(validateDiagramFigureMarkup(markup, "i", figure)).toEqual([]);
    expect(validateDiagramFigureMarkup(markup.replace('aria-labelledby="i-title"', 'aria-labelledby="missing"'), "i", figure).join(" ")).toMatch(/ID reference/);
    expect(validateDiagramFigureMarkup(markup.replace('alt="State lifecycle"', 'alt=""'), "i", figure).join(" ")).toMatch(/alt text is missing/);
    expect(validateDiagramFigureMarkup(markup.replace("<li>Idle to Busy (start)</li>", ""), "i", figure).join(" ")).toMatch(/relationship explanation/);
    expect(validateDiagramFigureMarkup(markup.replace('tabindex="0"', ""), "i", figure).join(" ")).toMatch(/keyboard focusable/);
    expect(validateDiagramFigureMarkup(markup.replace('id="i-title"', 'id="i-description"'), "i", figure).join(" ")).toMatch(/duplicated/);
  });

  it("uses unique title and description IDs for repeated figure occurrences", () => {
    const markup = diagramFigure(image(), SOURCE, "doc-diagram-1") + diagramFigure(image(), SOURCE, "doc-diagram-2");
    const ids = [...markup.matchAll(/\bid="([^"]+)"/g)].map(match => match[1]);
    expect(new Set(ids).size).toBe(ids.length);
    expect(markup).toContain('aria-labelledby="doc-diagram-1-title"');
    expect(markup).toContain('aria-labelledby="doc-diagram-2-title"');
  });

  it("shows the source and a visible note for a fallback, and never an <img>", () => {
    const out = diagramFigure({ kind: "fallback", reason: "unsupported_family", message: "the pie diagram family is not supported yet" }, "pie\n  \"a\": 1", "i");
    expect(out).not.toContain("<img");
    expect(out).toContain('<figure class="code"><figcaption>mermaid</figcaption>');
    expect(out).toContain('<p class="diagram-note" role="note"><strong>Diagram not drawn.</strong> the pie diagram family is not supported yet (unsupported_family).');
  });
});

describe("fences in rendered docs", () => {
  const blocksOf = (text: string) => prepareBlocks({ path: "code/specs/x.md", heading: null, sections: null }, `# X\n\n${text}`, 2, new Set(), null).blocks;
  const fence = "```mermaid\n" + SOURCE + "```\n";
  const cache = (hash: string, text: string) => memoryRepoIo({ [envelopePath(hash)]: text });
  const context = { sourcePath: "code/specs/x.md", pages: new Map() };

  it("leaves a mermaid fence as a code figure when no provider is wired (behaviour before MD05)", () => {
    const html = renderBlocks(blocksOf(fence), context);
    expect(html).toContain('<figure class="code"><figcaption>mermaid</figcaption>');
    expect(html).not.toContain("<img");
  });

  it("draws a fence from a cached envelope with a unique figure id per occurrence", () => {
    const hash = sourceSha256(fenceValue());
    const io = cache(hash, cliBuilderFixture("state", "envelope.json"));
    const diagrams = createSiteDiagrams(io);
    const html = renderBlocks(blocksOf(`${fence}\n${fence}`), { ...context, diagrams, idPrefix: "p3" });
    expect(html.match(/<img /g)?.length).toBe(2);
    expect(html).toContain('aria-labelledby="p3-diagram-1-title"');
    expect(html).toContain('aria-labelledby="p3-diagram-2-title"');
    expect(diagramAssetRoutes(diagrams)).toHaveLength(1); // identical diagrams share one asset
    expect(html).toContain(`src="/coding-adventures${diagramRoute(diagrams.assets()[0]!.fileName)}"`);
  });

  it("fails the build when a required diagram has no data, instead of publishing code as success", () => {
    const diagrams = createSiteDiagrams(memoryRepoIo({}));
    expect(() => renderBlocks(blocksOf(fence), { ...context, diagrams })).toThrow(/no_ir/);
  });

  it("fails the release build when the cached graph has no authored accessibility metadata", () => {
    const source = fenceValue();
    const hash = sourceSha256(source);
    const envelope = JSON.parse(cliBuilderFixture("state", "envelope.json")) as { diagram: Record<string, unknown> };
    delete envelope.diagram.accessibility;
    const diagrams = createSiteDiagrams(memoryRepoIo({ [envelopePath(hash)]: JSON.stringify(envelope) }));
    expect(() => renderBlocks(blocksOf(fence), { ...context, diagrams })).toThrow(/authored accessible title/);
  });

  it("can fall back visibly when diagrams are not required", () => {
    const diagrams = createSiteDiagrams(memoryRepoIo({}), false);
    const html = renderBlocks(blocksOf(fence), { ...context, diagrams });
    expect(html).toContain("Diagram not drawn.");
    expect(html).not.toContain("<img");
  });

  function fenceValue(): string {
    const [value] = mermaidFences(blocksOf(fence));
    return value!;
  }
});

describe("cachedEnvelopes", () => {
  it("looks a source up by its hash and treats anything else as missing", () => {
    const hash = "a".repeat(64);
    const source = cachedEnvelopes(memoryRepoIo({ [envelopePath(hash)]: "{}" }));
    expect(source.envelopeFor("x", hash)).toBe("{}");
    expect(source.envelopeFor("x", "b".repeat(64))).toBeNull();
    expect(source.envelopeFor("x", "../../etc/passwd")).toBeNull();
    expect(envelopePath(hash)).toBe(`${DIAGRAM_CACHE_DIR}/${hash}.envelope.json`);
  });
});

describe("mermaidFences", () => {
  it("finds fences at any depth, in order, and ignores other languages", () => {
    const text = "# T\n\n```mermaid\nflowchart LR\n  A --> B\n```\n\n- item\n\n  ```mermaid\n  flowchart TD\n    C --> D\n  ```\n\n> ```mermaid\n> flowchart TD\n>   E --> F\n> ```\n\n```js\nnot mermaid\n```\n";
    const found = mermaidFences(parseSource("a.md", text).children);
    expect(found).toHaveLength(3);
    expect(found[0]).toContain("A --> B");
    expect(found[2]).toContain("E --> F");
  });
});

describe("the pilot page (real repository)", () => {
  const io = gitRepoIo(repoRoot);
  const models = ["cli-builder"].map(slug => parseProductModel(JSON.parse(readFileSync(resolve(here, "data", `${slug}.product`), "utf8")), slug));

  it("draws the CLI Builder spec's command-tree diagram as an image, not ASCII art", () => {
    const diagrams = createSiteDiagrams(io);
    const pages = renderDocs(models, io, { routes: [], docs: [] }, "", diagrams);
    const page = pages.find(p => p.route === "/products/cli-builder/docs/why-a-json-shaped-cli/index.html")!;
    expect(page.html).toMatch(/<img src="\/coding-adventures\/products\/diagrams\/[0-9a-f]{16}\.svg" alt="CLI remote command routing"/);
    expect(page.html).toContain("The root command enters remote, which selects add, remove, rename, or set-url.");
    expect(page.html).toContain("<li>remote to add &lt;name&gt; &lt;url&gt;</li>");
    expect(page.html).not.toContain("program_root\n");
    const [asset] = diagrams.assets();
    expect(asset!.svg).toContain("add &lt;name&gt; &lt;url&gt;");
    expect(asset!.svg).not.toContain("<script");
    expect(diagramRoutes(models, io)).toEqual([diagramRoute(asset!.fileName)]);
  }, 60_000);

  it("is deterministic: two renders give identical HTML and identical asset bytes", () => {
    const a = createSiteDiagrams(io), b = createSiteDiagrams(io);
    const first = renderDocs(models, io, { routes: [], docs: [] }, "", a).map(p => p.html);
    const second = renderDocs(models, io, { routes: [], docs: [] }, "", b).map(p => p.html);
    expect(second).toEqual(first);
    expect(b.assets()).toEqual(a.assets());
  }, 60_000);
});
