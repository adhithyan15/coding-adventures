/**
 * stage.test.ts — render stage integration tests.
 *
 * Verifies stage shape and the full end-to-end transform.  Inputs
 * are constructed via the real parser (gfm-parser → ContentNode-ish
 * objects) so the round-trip exercises actual production code rather
 * than hand-rolled mock ASTs.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";

async function expectRejects(
  promise: Promise<unknown>,
  expected?: string | RegExp,
): Promise<void> {
  let caught: unknown;
  let threw = false;
  try {
    await promise;
  } catch (err) {
    threw = true;
    caught = err;
  }
  expect(threw).toBe(true);
  if (expected !== undefined) {
    const msg = caught instanceof Error ? caught.message : String(caught);
    if (typeof expected === "string") {
      expect(msg).toContain(expected);
    } else {
      expect(expected.test(msg)).toBe(true);
    }
  }
}
import {
  Kinds,
  streamOf,
  type ContentNode,
  type OutputProvenance,
} from "@coding-adventures/forme-types";
import {
  createCancellationTokenSource,
  inMemoryCache,
  inMemoryEventBus,
  noOpTelemetryEmitter,
  silentLogger,
  systemClock,
  deniedEnvApi,
  deniedFilesystemApi,
  deniedNetworkApi,
  deniedShellApi,
  deniedStorageApi,
  type StageContext,
} from "@coding-adventures/forme-stage";
import { parse as parseGfm } from "@coding-adventures/gfm-parser";
import {
  emptyStyleDocument,
  sel,
  styleRuleId,
  type StyleDocument,
} from "@coding-adventures/forme-style-ir";
import renderStatic from "../src/index.js";

const MODULE_ASSET_ID = "01952c0d-7e63-7000-8000-000000000090" as never;
const MODULE_SHA256 = "a".repeat(64);

function interactivityDocument(overrides: Record<string, unknown> = {}) {
  return {
    kind: "Interactivity",
    version: 1,
    state: [],
    bindings: [],
    handlers: [],
    islands: [{
      id: "counter",
      packageName: "@example/counter-island",
      export: "enhanceCounter",
      target: { kind: "element", id: "counter" },
      fallback: { kind: "element", id: "counter-fallback" },
      activation: "load",
      config: { step: 1 },
    }],
    ...overrides,
  };
}

function makeCtx(overrides: Partial<StageContext> = {}): StageContext {
  return {
    logger: silentLogger(),
    cancellation: createCancellationTokenSource().token,
    time: systemClock(),
    cache: inMemoryCache(),
    telemetry: noOpTelemetryEmitter(),
    storage: deniedStorageApi(),
    network: deniedNetworkApi(),
    env: deniedEnvApi(),
    filesystem: deniedFilesystemApi(),
    shell: deniedShellApi(),
    events: inMemoryEventBus(),
    ...overrides,
  };
}

let seq = 0;
function makeNode(opts: {
  sourcePath: string;
  markdown: string;
  frontmatter?: Record<string, string>;
  route?: string | null;
}): ContentNode {
  seq++;
  const id = `00000000-0000-7000-8000-${String(seq).padStart(12, "0")}` as ContentNode["identity"];
  return {
    identity: id,
    revision: ("blake2b:" + "0".repeat(64)) as ContentNode["revision"],
    document: parseGfm(opts.markdown) as unknown as ContentNode["document"],
    frontmatter: opts.frontmatter ?? {},
    route: opts.route === undefined ? `/routed/${seq}.html` : opts.route,
    assetRefs: [],
    sourcePath: opts.sourcePath,
  };
}

async function* fromArray<T>(items: readonly T[]): AsyncGenerator<T, void, void> {
  for (const item of items) yield item;
}

async function runRender(
  nodes: ContentNode[],
  config: object = {},
  ctx: StageContext = makeCtx(),
) {
  const out: unknown[] = [];
  const iter = renderStatic.run(fromArray(nodes) as never, config as never, ctx) as AsyncIterable<unknown>;
  for await (const v of iter) out.push(v);
  return out as Array<{
    route: string;
    html: string;
    provenance: OutputProvenance;
    meta: { title: string; description: string | null; canonicalUrl: string | null };
    usedStyle: readonly unknown[];
    usedIslands: readonly unknown[];
    islandModules: readonly unknown[];
    usedAssets: readonly unknown[];
  }>;
}

describe("renderStatic — stage shape", () => {
  it("declares Stream<ContentNode> in / Stream<RenderedPage> out", () => {
    expect(renderStatic.consumes).toEqual(streamOf(Kinds.ContentNode));
    expect(renderStatic.produces).toEqual(streamOf(Kinds.RenderedPage));
  });

  it("declares no capabilities", () => {
    expect(renderStatic.capabilities).toEqual([]);
  });

  it("rejects hostile top-level config without invoking traps", async () => {
    const node = makeNode({ sourcePath: "p.md", markdown: "# x\n" });
    await expectRejects(runRender([node], new Proxy({}, {})), /config must be a plain object/);
    let reads = 0;
    const config = {} as Record<string, unknown>;
    Object.defineProperty(config, "siteTitle", { enumerable: true, get: () => { reads++; return "trap"; } });
    await expectRejects(runRender([node], config), /must not be an accessor/);
    expect(reads).toBe(0);

    let proxyReads = 0;
    const modules = new Proxy([], { get(target, key, receiver) { proxyReads++; return Reflect.get(target, key, receiver); } });
    await expectRejects(runRender([node], { islandModules: modules }), /must be an array/);
    expect(proxyReads).toBe(0);
  });

  it("targets apiVersion 2", () => {
    expect(renderStatic.apiVersion).toBe(2);
  });

  it("has a configSchema covering public metadata", () => {
    const schema = renderStatic.configSchema as {
      type?: unknown;
      properties?: Record<string, { type?: unknown }>;
    } | null;
    expect(schema?.type).toBe("object");
    expect(schema?.properties?.siteTitle).toEqual({ type: "string" });
    expect(schema?.properties?.siteUrl).toEqual({ type: "string" });
    expect(schema?.properties?.siteHomeRoute).toEqual({ type: "string" });
    expect(schema?.properties?.rssRoute).toEqual({ type: "string" });
    expect(schema?.properties?.atomRoute).toEqual({ type: "string" });
  });
});

describe("renderStatic — single-node rendering", () => {
  it("emits one RenderedPage per input ContentNode", async () => {
    const out = await runRender([
      makeNode({ sourcePath: "posts/hello.md", markdown: "# Hello\n\nWorld.\n" }),
      makeNode({ sourcePath: "posts/two.md",   markdown: "# Two\n" }),
    ]);
    expect(out.length).toBe(2);
  });

  it("HTML is a self-contained document", async () => {
    const [page] = await runRender([
      makeNode({ sourcePath: "posts/hello.md", markdown: "# Hello\n\nBody.\n" }),
    ]);
    expect(/^<!DOCTYPE html>/.test(page!.html)).toBe(true);
    expect(page!.html).toContain("<h1>Hello</h1>");
    expect(page!.html).toContain("<p>Body.</p>");
    expect(page!.html).not.toContain("<style>");
  });

  it("uses the canonical ContentNode route", async () => {
    const [page] = await runRender(
      [makeNode({
        sourcePath: "posts/routed.md",
        markdown: "# x\n",
        route: "/canonical/from-router.html",
      })],
    );
    expect(page!.route).toBe("/canonical/from-router.html");
  });

  it("rejects an unrouted ContentNode with an actionable diagnostic", async () => {
    const node = makeNode({
      sourcePath: "posts/unrouted.md",
      markdown: "# x\n",
      route: null,
    });
    await expectRejects(
      runRender([node]),
      `forme-render-static: ContentNode ${node.identity} (posts/unrouted.md) has no route; add forme-router upstream`,
    );
  });

  it("title from frontmatter wins over h1", async () => {
    const [page] = await runRender([
      makeNode({
        sourcePath: "posts/p.md",
        markdown: "# From H1\n",
        frontmatter: { title: "From Frontmatter" },
      }),
    ]);
    expect(page!.meta.title).toBe("From Frontmatter");
    expect(page!.html).toContain("<title>From Frontmatter</title>");
  });

  it("title falls back to first h1 when frontmatter is absent", async () => {
    const [page] = await runRender([
      makeNode({ sourcePath: "posts/p.md", markdown: "# From H1\n\nbody\n" }),
    ]);
    expect(page!.meta.title).toBe("From H1");
  });

  it("title falls back to slug when no h1 either", async () => {
    const [page] = await runRender([
      makeNode({ sourcePath: "posts/no-heading.md", markdown: "body only\n" }),
    ]);
    expect(page!.meta.title).toBe("no-heading");
  });

  it("carries the input logical and revision IDs through provenance", async () => {
    const node = makeNode({ sourcePath: "p.md", markdown: "# x\n" });
    const [page] = await runRender([node]);
    expect(page!.provenance.contributors[0]?.identity).toBe(node.identity);
    expect(page!.provenance.contributors).toEqual([{
      identity: node.identity,
      revision: node.revision,
    }]);
    expect(/^blake2b:[0-9a-f]{64}$/.test(page!.provenance.revision)).toBe(true);
  });

  it("leaves usage accumulators empty when no style or assets are configured", async () => {
    const [page] = await runRender([
      makeNode({ sourcePath: "p.md", markdown: "# x\n" }),
    ]);
    expect(page!.usedStyle).toEqual([]);
    expect(page!.usedIslands).toEqual([]);
    expect(page!.usedAssets).toEqual([]);
    expect(page!.islandModules).toEqual([]);
  });

  it("resolves authored element references and selects exact reviewed island modules", async () => {
    const route = "/interactive.html";
    const [page] = await runRender([
      makeNode({
        sourcePath: "interactive.md",
        route,
        markdown: '<section id="counter-fallback"><button id="counter">Count</button></section>\n',
      }),
    ], {
      interactivity: [{ route, document: interactivityDocument() }],
      islandModules: [{
        packageName: "@example/counter-island",
        export: "enhanceCounter",
        assetId: MODULE_ASSET_ID,
        sha256: MODULE_SHA256,
      }],
      allowExecutableAssets: true,
    });

    expect(page!.usedIslands).toEqual(["counter"]);
    expect(page!.islandModules).toEqual([{
      island: "counter",
      asset: MODULE_ASSET_ID,
      packageName: "@example/counter-island",
      export: "enhanceCounter",
      sha256: MODULE_SHA256,
    }]);
    expect(page!.usedAssets).toEqual([MODULE_ASSET_ID]);
    expect(page!.html).not.toContain("<script");
  });

  it("requires explicit executable-output authority for reviewed script mappings", async () => {
    const route = "/interactive.html";
    await expectRejects(runRender([makeNode({
      sourcePath: "interactive.md",
      route,
      markdown: '<div id="counter-fallback"><button id="counter"></button></div>\n',
    })], {
      interactivity: [{ route, document: interactivityDocument() }],
      islandModules: [{
        packageName: "@example/counter-island",
        export: "enhanceCounter",
        assetId: MODULE_ASSET_ID,
        sha256: MODULE_SHA256,
      }],
    }), /allowExecutableAssets: true/);
  });

  it("rejects missing, ambiguous, and raw-text-only authored element references", async () => {
    const route = "/bad.html";
    const config = {
      interactivity: [{ route, document: interactivityDocument() }],
      islandModules: [{
        packageName: "@example/counter-island",
        export: "enhanceCounter",
        assetId: MODULE_ASSET_ID,
        sha256: MODULE_SHA256,
      }],
      allowExecutableAssets: true,
    };

    await expectRejects(runRender([
      makeNode({ sourcePath: "missing.md", route, markdown: '<button id="counter">Count</button>\n' }),
    ], config), /element id "counter-fallback" is missing/);

    await expectRejects(runRender([
      makeNode({
        sourcePath: "duplicate.md",
        route,
        markdown: '<div id="counter-fallback"></div><button id="counter"></button><i id="counter"></i>\n',
      }),
    ], config), /element id "counter" is ambiguous/);

    await expectRejects(runRender([
      makeNode({
        sourcePath: "raw-text.md",
        route,
        markdown: '<button id="counter"></button><script>const fake = \'<div id="counter-fallback">\';</script>\n',
      }),
    ], config), /element id "counter-fallback" is missing/);
  });

  it("fails closed for missing or duplicate reviewed module mappings", async () => {
    const route = "/interactive.html";
    const node = makeNode({
      sourcePath: "interactive.md",
      route,
      markdown: '<div id="counter-fallback"><button id="counter"></button></div>\n',
    });
    const interactivity = [{ route, document: interactivityDocument() }];

    await expectRejects(
      runRender([node], { interactivity, islandModules: [], allowExecutableAssets: true }),
      /has no reviewed module mapping/,
    );
    await expectRejects(runRender([node], {
      interactivity,
      islandModules: [
        { packageName: "@example/counter-island", export: "enhanceCounter", assetId: MODULE_ASSET_ID, sha256: MODULE_SHA256 },
        { packageName: "@example/counter-island", export: "enhanceCounter", assetId: MODULE_ASSET_ID, sha256: MODULE_SHA256 },
      ],
      allowExecutableAssets: true,
    }), /duplicate island module mapping/);
  });

  it("rejects configured interactivity routes that match no rendered page", async () => {
    await expectRejects(runRender([
      makeNode({ sourcePath: "static.md", route: "/static.html", markdown: "Static.\n" }),
    ], {
      interactivity: [{ route: "/typo.html", document: interactivityDocument({ islands: [] }) }],
      islandModules: [],
    }), /configured interactivity route "\/typo.html" did not match/);
  });

  it("renders resolved assets as placeholders and records unique usage", async () => {
    const node = makeNode({
      sourcePath: "posts/p.md",
      markdown: "![Cat](../images/cat.png)\n",
    });
    const assetId = "01952c0d-7e63-7000-8000-000000000099" as never;
    const resolved: ContentNode = {
      ...node,
      assetRefs: [
        {
          id: assetId,
          nodePath: [0, 0],
          role: "image",
          sourcePath: "images/cat.png",
          urlSuffix: "#thumbnail",
        },
        {
          id: assetId,
          nodePath: [0, 0],
          role: "image",
          sourcePath: "images/cat.png",
          urlSuffix: "#thumbnail",
        },
      ],
    };
    await expectRejects(runRender([resolved]), /duplicate image AssetRef/);
    const missing = {
      ...resolved,
      assetRefs: [{ ...resolved.assetRefs[0]!, nodePath: [99] }],
    };
    await expectRejects(runRender([missing]), /does not target an image node/);

    const unrelatedId = "01952c0d-7e63-7000-8000-000000000098" as never;
    const oneRef = {
      ...resolved,
      assetRefs: [
        resolved.assetRefs[0]!,
        { id: unrelatedId, nodePath: [], role: "font" as const, sourcePath: "fonts/site.woff2" },
      ],
    };
    const [page] = await runRender([oneRef]);
    expect(page!.html).toContain(`src="forme-asset:${assetId}#thumbnail"`);
    expect(page!.html).not.toContain("../images/cat.png");
    expect(page!.usedAssets).toEqual([assetId]);
    const image = node.document.children[0] as { children: readonly [{ destination: string }] };
    expect(image.children[0].destination).toBe("../images/cat.png");
  });

  it("matches Style IR in source order and inlines an AOT per-page slice", async () => {
    const empty = emptyStyleDocument();
    const style: StyleDocument = {
      ...empty,
      contexts: ["dark"],
      rules: [
        {
          id: styleRuleId("paragraph"),
          selector: sel.type("p"),
          properties: [{ kind: "color", value: { kind: "named", name: "navy" } }],
        },
        {
          id: styleRuleId("unused-table"),
          selector: sel.type("table"),
          properties: [{ kind: "color", value: { kind: "named", name: "red" } }],
        },
        {
          id: styleRuleId("paragraph-dark"),
          selector: sel.type("p"),
          properties: [{ kind: "color", value: { kind: "named", name: "white" } }],
          context: "dark",
        },
      ],
    };
    const [page] = await runRender([
      makeNode({ sourcePath: "p.md", markdown: "# Heading\n\nBody.\n" }),
    ], { style, activeStyleContexts: ["dark"] });

    expect(page!.usedStyle).toEqual(["paragraph", "paragraph-dark"]);
    expect(page!.html).toContain("p {\n  color: navy;");
    expect(page!.html).toContain("@media (prefers-color-scheme: dark)");
    expect(page!.html).not.toContain("unused-table");
    expect(page!.html).not.toContain("color: red");
    expect(page!.html).toContain('<meta name="color-scheme" content="light dark">');
  });

  it("rejects an unresolved named theme", async () => {
    const style = { ...emptyStyleDocument(), theme: "night" };
    await expectRejects(
      runRender([makeNode({ sourcePath: "p.md", markdown: "Body.\n" })], { style }),
      'forme-render-static: StyleDocument theme "night" is unresolved; compose it before rendering',
    );
  });

  it("leaves optional metadata null without public-site config", async () => {
    const [page] = await runRender([
      makeNode({ sourcePath: "p.md", markdown: "# x\n" }),
    ]);
    expect(page!.meta.description).toBeNull();
  });

  it("emits project-page-safe canonical, description, and feed discovery metadata", async () => {
    const [page] = await runRender([
      makeNode({
        sourcePath: "p.md",
        markdown: "# Post\n",
        route: "/blog/post.html",
        frontmatter: { excerpt: 'A useful "post".' },
      }),
    ], {
      siteTitle: "Coding Adventures",
      siteUrl: "https://example.com/coding-adventures/",
      siteHomeRoute: "/blog/index.html",
      rssRoute: "/blog/rss.xml",
      atomRoute: "/blog/atom.xml",
    });

    expect(page!.meta.description).toBe('A useful "post".');
    expect(page!.meta.canonicalUrl)
      .toBe("https://example.com/coding-adventures/blog/post.html");
    expect(page!.html).toContain('<meta name="description" content="A useful &quot;post&quot;.">');
    expect(page!.html).toContain('<link rel="canonical" href="https://example.com/coding-adventures/blog/post.html">');
    expect(page!.html).toContain('type="application/rss+xml"');
    expect(page!.html).toContain('href="https://example.com/coding-adventures/blog/atom.xml"');
    expect(page!.html).toContain('<header><a href="https://example.com/coding-adventures/blog/index.html">');
  });
});

describe("renderStatic — siteTitle config", () => {
  it("renders a header when siteTitle is provided", async () => {
    const [page] = await runRender(
      [makeNode({ sourcePath: "p.md", markdown: "# x\n" })],
      { siteTitle: "My Blog" },
    );
    expect(page!.html).toContain(`<header><a href="/">My Blog</a></header>`);
  });

  it("omits header when siteTitle is empty or unset", async () => {
    const [page] = await runRender([
      makeNode({ sourcePath: "p.md", markdown: "# x\n" }),
    ]);
    expect(page!.html).not.toContain("<header>");
  });
});

describe("renderStatic — markdown coverage", () => {
  it("renders headings, paragraphs, lists, code, blockquote", async () => {
    const md = [
      "# Heading 1",
      "",
      "Paragraph with *emphasis* and **strong**.",
      "",
      "- item 1",
      "- item 2",
      "",
      "```ts",
      "const x: number = 1;",
      "```",
      "",
      "> A blockquote.",
      "",
    ].join("\n");
    const [page] = await runRender([makeNode({ sourcePath: "p.md", markdown: md })]);
    expect(page!.html).toContain("<h1>Heading 1</h1>");
    expect(page!.html).toContain("<em>emphasis</em>");
    expect(page!.html).toContain("<strong>strong</strong>");
    expect(page!.html).toContain("<li>item 1</li>");
    expect(/<code class="language-ts">const x: number = 1;\n<\/code>/.test(page!.html)).toBe(true);
    expect(page!.html).toContain("<blockquote>");
  });
});

describe("renderStatic — cancellation", () => {
  it("throws when cancellation is requested mid-stream", async () => {
    const cs = createCancellationTokenSource();
    const ctx = makeCtx({ cancellation: cs.token });
    cs.cancel("test");
    const nodes = [makeNode({ sourcePath: "p.md", markdown: "# x\n" })];
    await expectRejects(runRender(nodes, {}, ctx));
  });
});

describe("renderStatic — empty stream", () => {
  it("emits nothing when given no input", async () => {
    const out = await runRender([]);
    expect(out).toEqual([]);
  });
});
