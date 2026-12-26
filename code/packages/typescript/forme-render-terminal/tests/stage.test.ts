import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  Kinds,
  streamOf,
  type ContentNode,
  type TerminalBuffer,
} from "@coding-adventures/forme-types";
import {
  createCancellationTokenSource,
  deniedEnvApi,
  deniedFilesystemApi,
  deniedNetworkApi,
  deniedShellApi,
  deniedStorageApi,
  inMemoryCache,
  inMemoryEventBus,
  noOpTelemetryEmitter,
  silentLogger,
  systemClock,
  type StageContext,
} from "@coding-adventures/forme-stage";
import { emptyStyleDocument, sel, styleRuleId } from "@coding-adventures/forme-style-ir";
import { createOutputProvenance } from "@coding-adventures/forme-identity";
import renderTerminal, {
  HtmlAttributeBudgetExceededError,
  HtmlNodeBudgetExceededError,
  packageTerminal,
} from "../src/index.js";

function isPlainObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function expectMatchObject(actual: unknown, expected: Record<string, unknown>): void {
  expect(isPlainObject(actual)).toBe(true);
  const record = actual as Record<string, unknown>;
  for (const [key, value] of Object.entries(expected)) {
    if (isPlainObject(value) && isPlainObject(record[key])) {
      expectMatchObject(record[key], value);
    } else {
      expect(record[key]).toEqual(value);
    }
  }
}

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

const ID = "00000000-0000-7000-8000-000000000001" as ContentNode["identity"];
const REV = ("blake2b:" + "1".repeat(64)) as ContentNode["revision"];
const PROVENANCE = createOutputProvenance([{ identity: ID, revision: REV }]);

function context(): StageContext {
  return {
    logger: silentLogger(), cancellation: createCancellationTokenSource().token,
    time: systemClock(), cache: inMemoryCache(), telemetry: noOpTelemetryEmitter(),
    storage: deniedStorageApi(), network: deniedNetworkApi(), env: deniedEnvApi(),
    filesystem: deniedFilesystemApi(), shell: deniedShellApi(), events: inMemoryEventBus(),
  };
}

async function* values<T>(items: readonly T[]): AsyncGenerator<T> { for (const item of items) yield item; }

function node(): ContentNode {
  return {
    identity: ID, revision: REV, route: "/blog/hello.html", sourcePath: "hello.md",
    frontmatter: {},
    assetRefs: [{ id: ID, nodePath: [3], role: "image", sourcePath: "hero.png" }],
    document: {
      type: "document",
      children: [
        { type: "heading", level: 1, children: [{ type: "text", value: "Hello\u001b[31m" }] },
        { type: "paragraph", children: [
          { type: "text", value: "Fallback " },
          { type: "strong", children: [{ type: "text", value: "works" }] },
        ] },
        { type: "raw_block", format: "html", value: "<div id=\"fallback\"><script>bad()</script>Raw fallback</div>" },
        { type: "image", destination: "hero.png", title: null, alt: "Hero" },
      ],
    },
  } as ContentNode;
}

const theme = {
  ...emptyStyleDocument(),
  rules: [
    { id: styleRuleId("heading"), selector: sel.heading(1), properties: [
      { kind: "font-weight" as const, value: 700 },
      { kind: "padding" as const, value: { top: { unit: "pt" as const, value: 1 }, right: { unit: "pt" as const, value: 1 }, bottom: { unit: "pt" as const, value: 1 }, left: { unit: "pt" as const, value: 1 } } },
    ] },
    { id: styleRuleId("strong"), selector: sel.type("strong"), properties: [{ kind: "font-weight" as const, value: 700 }] },
  ],
};

const interactivity = [{ route: "/blog/hello.html", document: {
  kind: "Interactivity", version: 1, state: [], bindings: [], handlers: [],
  islands: [{
    id: "explorer", packageName: "@example/explorer", export: "enhance",
    target: { kind: "element", id: "fallback" }, fallback: { kind: "element", id: "fallback" },
    activation: "load", config: {},
  }],
} }];

describe("render-terminal stage", () => {
  it("declares the backend boundary and no authority", () => {
    expect(renderTerminal.consumes).toEqual(streamOf(Kinds.ContentNode));
    expect(renderTerminal.produces).toEqual(streamOf(Kinds.TerminalBuffer));
    expect(renderTerminal.capabilities).toEqual([]);
    expect(packageTerminal.consumes).toEqual(streamOf(Kinds.TerminalBuffer));
    expect(packageTerminal.produces).toEqual(Kinds.DeployArtifact);
  });

  it("renders safe ANSI while preserving fallback and reporting every degradation", async () => {
    const result: TerminalBuffer[] = [];
    const output = renderTerminal.run(values([node()]) as never, { style: theme, interactivity } as never, context()) as AsyncIterable<TerminalBuffer>;
    for await (const item of output) result.push(item);
    expect(result).toHaveLength(1);
    expect(/\u001b\[1mHello\[31m\n\n\u001b\[0m/.test(result[0]!.text)).toBe(true);
    expect(result[0]!.text).toContain("Fallback");
    expect(result[0]!.text).not.toContain("<script>");
    expect(result[0]!.usedStyle).toEqual(["heading", "strong"]);
    expect(result[0]!.degradations.map(item => item.code)).toEqual([
      "raw-node-dropped", "asset-reference-dropped", "style-property-dropped", "interactivity-dropped",
    ]);
  });

  it("rejects unrouted content and unresolved themes", async () => {
    const unrouted = { ...node(), route: null };
    const consume = async (input: ContentNode, style = theme) => {
      for await (const _ of renderTerminal.run(values([input]) as never, { style } as never, context()) as AsyncIterable<unknown>) { /* drain */ }
    };
    await expectRejects(consume(unrouted), /no route/);
    const hostilePath = { ...unrouted, sourcePath: "bad\u001b]52;c;x\u0007\u202E.md" };
    let message = "";
    try { await consume(hostilePath); } catch (error) { message = (error as Error).message; }
    expect(message).toContain("bad\\u{1b}]52;c;x\\u{7}\\u{202e}.md");
    expect(/[\u001b\u0007\u202e]/.test(message)).toBe(false);
    await expectRejects(consume(node(), { ...theme, theme: "missing" }), /unresolved/);
  });

  it("renders every portable Document AST family", async () => {
    const complete = {
      ...node(),
      route: "/complete",
      assetRefs: [],
      document: { type: "document", children: [
        { type: "code_block", language: "ts", value: "const x = 1;" },
        { type: "blockquote", children: [{ type: "paragraph", children: [{ type: "text", value: "quote" }] }] },
        { type: "list", ordered: true, start: 3, tight: false, children: [
          { type: "list_item", children: [{ type: "paragraph", children: [{ type: "text", value: "item" }] }] },
          { type: "task_item", checked: true, children: [{ type: "paragraph", children: [{ type: "text", value: "done" }] }] },
        ] },
        { type: "thematic_break" },
        { type: "table", align: [null], children: [
          { type: "table_row", isHeader: true, children: [{ type: "table_cell", children: [{ type: "text", value: "head" }] }] },
        ] },
        { type: "paragraph", children: [
          { type: "emphasis", children: [{ type: "text", value: "em" }] },
          { type: "strikethrough", children: [{ type: "text", value: "strike" }] },
          { type: "code_span", value: "code" },
          { type: "link", destination: "https://example.com\u001b[1m", title: null, children: [{ type: "text", value: "link" }] },
          { type: "autolink", destination: "a@example.com", isEmail: true },
          { type: "raw_inline", format: "latex", value: "\\bad" },
          { type: "hard_break" },
          { type: "soft_break" },
        ] },
      ] },
    } as ContentNode;
    const structuralTheme = {
      ...emptyStyleDocument(),
      rules: [
        { id: styleRuleId("and-not"), selector: sel.and(sel.type("strong"), sel.not(sel.type("em"))), properties: [{ kind: "font-weight" as const, value: 700 }] },
        { id: styleRuleId("child"), selector: sel.childOf(sel.type("p"), sel.type("strong")), properties: [{ kind: "font-weight" as const, value: 700 }] },
        { id: styleRuleId("descendant"), selector: sel.descendantOf(sel.type("p"), sel.type("strong")), properties: [{ kind: "font-weight" as const, value: 700 }] },
        { id: styleRuleId("never"), selector: sel.or(sel.custom("x"), sel.tag("x"), sel.id("x"), sel.role("x"), sel.nth(sel.type("p"), 0), sel.adjacent(sel.type("p"), sel.type("p"))), properties: [{ kind: "font-weight" as const, value: 700 }] },
      ],
    };
    const results: TerminalBuffer[] = [];
    for await (const item of renderTerminal.run(values([complete]) as never, { style: structuralTheme } as never, context()) as AsyncIterable<TerminalBuffer>) results.push(item);
    expect(results[0]!.text).toContain("3. item");
    expect(results[0]!.text).toContain("[x] done");
    expect(results[0]!.text).toContain("> quote");
    expect(results[0]!.text).toContain("link <https://example.com[1m>");
    expect(results[0]!.degradations).toHaveLength(1);
    expectMatchObject(results[0]!.degradations[0], { code: "raw-node-dropped", format: "latex" });
  });

  it("fails closed on malformed renderer config", async () => {
    const drain = async (config: unknown) => {
      for await (const _ of renderTerminal.run(values([node()]) as never, config as never, context()) as AsyncIterable<unknown>) { /* drain */ }
    };
    await expectRejects(drain({ unknown: true }), /unknown/);
    await expectRejects(drain({ activeStyleContexts: "screen" }), /bounded array/);
    await expectRejects(drain({ interactivity: "bad" }), /bounded array/);
    await expectRejects(drain({ interactivity: [{ route: "bad", document: interactivity[0]!.document }] }), /route is invalid/);
    await expectRejects(drain({ interactivity: [interactivity[0], interactivity[0]] }), /duplicate interactivity route/);
    await expectRejects(drain({ activeStyleContexts: ["x".repeat(129)] }), /bounded string/);
    const accessor = {} as Record<string, unknown>;
    Object.defineProperty(accessor, "style", { get: () => theme });
    await expectRejects(drain(accessor), /accessor/);
    const symbolConfig = {};
    Object.defineProperty(symbolConfig, Symbol("hidden"), { get: () => { throw new Error("must not run"); } });
    expect(await drain(symbolConfig)).toBeUndefined();
    const sparse = new Array(1);
    await expectRejects(drain({ activeStyleContexts: sparse }), /data element/);
    const arrayAccessor: unknown[] = [];
    Object.defineProperty(arrayAccessor, "0", { get: () => "screen" });
    Object.defineProperty(arrayAccessor, "length", { value: 1 });
    await expectRejects(drain({ activeStyleContexts: arrayAccessor }), /data element/);
    expect(await drain({ activeStyleContexts: ["screen"] })).toBeUndefined();
    const cycle: any = {};
    cycle.self = cycle;
    await expectRejects(drain({ style: cycle }), /cycles/);
    await expectRejects(drain({ style: new Date() }), /plain objects/);
    await expectRejects(drain({ ["x".repeat(257)]: true }), /unsafe field name/);
    const namedArray = ["screen"];
    Object.defineProperty(namedArray, "x".repeat(33), { enumerable: true, value: true });
    await expectRejects(drain({ activeStyleContexts: namedArray }), /unsafe array property/);
  });

  it("rejects malformed ContentNode and Document AST shapes at the boundary", async () => {
    const drain = async (input: unknown) => {
      for await (const _ of renderTerminal.run(values([input]) as never, {} as never, context()) as AsyncIterable<unknown>) { /* drain */ }
    };
    const invalid: unknown[] = [
      { ...node(), identity: "bad" },
      { ...node(), revision: "bad" },
      { ...node(), route: 3 },
      { ...node(), sourcePath: 3 },
      { ...node(), frontmatter: [] },
      { ...node(), frontmatter: { value: NaN } },
      { ...node(), assetRefs: [{ ...node().assetRefs[0], id: "bad" }] },
      { ...node(), assetRefs: [{ ...node().assetRefs[0], nodePath: [-1] }] },
      { ...node(), assetRefs: [{ ...node().assetRefs[0], role: "bad" }] },
      { ...node(), assetRefs: [{ ...node().assetRefs[0], sourcePath: 4 }] },
      { ...node(), document: { type: "unknown" } },
      { ...node(), document: { type: "heading", level: 9, children: [] } },
      { ...node(), document: { type: "table", align: ["diagonal"], children: [] } },
      { ...node(), document: { type: "autolink", destination: "x", isEmail: "yes" } },
    ];
    for (const value of invalid) await expectRejects(drain(value), /forme-render-terminal/);
    await expectRejects(drain({ ...node(), frontmatter: { ["x".repeat(257)]: true } }), /unsafe field name/);
  });

  it("bounds adversarial document and raw-HTML structure", async () => {
    const drain = async (input: ContentNode) => {
      for await (const _ of renderTerminal.run(values([input]) as never, {} as never, context()) as AsyncIterable<unknown>) { /* drain */ }
    };
    let child: any = { type: "text", value: "deep" };
    for (let index = 0; index < 514; index++) child = { type: "strong", children: [child] };
    await expectRejects(drain({ ...node(), document: { type: "document", children: [child] } } as ContentNode), /structural limit/);
    const hugeRaw = { ...node(), document: { type: "document", children: [
      { type: "raw_block", format: "html", value: `<p>${"x".repeat(1_048_576)}</p>` },
    ] } } as ContentNode;
    await expectRejects(drain(hugeRaw), /raw HTML exceeds/);
  });

  // Render raw HTML blocks and hand back whatever the stage threw, if anything.
  async function renderRawHtml(...fragments: string[]): Promise<unknown> {
    const children = fragments.map(value => ({ type: "raw_block", format: "html", value }));
    const input = { ...node(), assetRefs: [], document: { type: "document", children } } as ContentNode;
    try {
      for await (const _ of renderTerminal.run(values([input]) as never, {} as never, context()) as AsyncIterable<unknown>) { /* drain */ }
    } catch (error) {
      return error;
    }
    return undefined;
  }

  it("stops a formatting-element reconstruction bomb while parsing", async () => {
    // 37 KB that asks for about 4,000,000 elements. The error class is thrown
    // only from inside the parse, so it proves the tree was never completed.
    const openers = Array.from({ length: 2_000 }, (_, i) => `<b id=${i}>`).join("");
    const started = performance.now();
    const caught = await renderRawHtml(`<p>${openers}</p>${"<p>x</p>".repeat(2_000)}`);
    const elapsed = performance.now() - started;
    expect(caught instanceof HtmlNodeBudgetExceededError).toBe(true);
    expect((caught as Error).message).toBe("forme-render-terminal: raw HTML exceeds the structural limit");
    expect(elapsed < 1_000).toBe(true);
  });

  it("renders raw HTML just under the node limit and stops just over it", async () => {
    // The walk counts the fragment root too, so 19,999 elements is the most.
    expect(await renderRawHtml("<br>".repeat(19_999))).toBe(undefined);
    const fromWalk = await renderRawHtml("<br>".repeat(20_000));
    expect(fromWalk instanceof HtmlNodeBudgetExceededError).toBe(true);
    expect(await renderRawHtml("<br>".repeat(20_001)) instanceof HtmlNodeBudgetExceededError).toBe(true);
    // Text and comments are charged too; text that merges is charged once.
    for (const unit of ["<br>x", "<br><!---->"]) {
      expect(await renderRawHtml(unit.repeat(10_001)) instanceof HtmlNodeBudgetExceededError).toBe(true);
    }
    expect(await renderRawHtml("a</x>".repeat(30_000))).toBe(undefined);
  });

  it("shares one node budget across the raw HTML of a document", async () => {
    // The first block spends 15,001 nodes, so the second parse may make 4,999.
    const first = "<br>".repeat(15_000);
    expect(await renderRawHtml(first, "<br>".repeat(4_998))).toBe(undefined);
    expect(await renderRawHtml(first, "<br>".repeat(5_000)) instanceof HtmlNodeBudgetExceededError).toBe(true);
  });

  it("charges nodes the text walk never visits to the document budget", async () => {
    // Each block rebuilds 100 unclosed <b>s in 100 paragraphs inside a
    // <template>, about 10,000 nodes that never reach the terminal text.
    const openers = Array.from({ length: 100 }, (_, i) => `<b id=${i}>`).join("");
    const block = `<template><p>${openers}</p>${"<p>x</p>".repeat(100)}</template>`;
    expect(await renderRawHtml(block)).toBe(undefined);
    expect(await renderRawHtml(...Array<string>(100).fill(block)) instanceof HtmlNodeBudgetExceededError).toBe(true);
    // The same for the children of a foreign-content <style>.
    const style = `<svg><style>${"<g></g>".repeat(15_000)}</style></svg>`;
    expect(await renderRawHtml(style)).toBe(undefined);
    expect(await renderRawHtml(style, style) instanceof HtmlNodeBudgetExceededError).toBe(true);
  });

  // `count` distinct attribute names: "a0 a1 a2 ...".
  const manyAttributes = (count: number): string => Array.from({ length: count }, (_, i) => `a${i}`).join(" ");

  it("stops attribute-heavy adoption-agency clones while parsing", async () => {
    // Each </b> clones <b> and all 20,000 attributes into more of the <div>s.
    const bomb = `<i><u><s><b ${manyAttributes(20_000)}>${"<div>".repeat(3_200)}${"</b>".repeat(400)}`;
    const started = performance.now();
    const caught = await renderRawHtml(bomb);
    const elapsed = performance.now() - started;
    expect(caught instanceof HtmlAttributeBudgetExceededError).toBe(true);
    expect((caught as Error).message).toBe("forme-render-terminal: raw HTML exceeds the 100000-attribute limit");
    expect(elapsed < 3_000).toBe(true);
  });

  it("shares the attribute budgets across the raw HTML of a document", async () => {
    // One block rebuilds a 100-attribute <b> 400 times: about 40,000 attributes.
    const block = `<p><b ${manyAttributes(100)}></p>${"<p>x</p>".repeat(400)}</b>`;
    expect(await renderRawHtml(block, block)).toBe(undefined);
    expect(await renderRawHtml(block, block, block) instanceof HtmlAttributeBudgetExceededError).toBe(true);
    // And the text of the attributes: about 800,000 code units a block.
    const long = `<p><b x="${"v".repeat(100_000)}"></p>${"<p>x</p>".repeat(7)}</b>`;
    expect(await renderRawHtml(long, long)).toBe(undefined);
    const caught = await renderRawHtml(long, long, long);
    expect(caught instanceof HtmlAttributeBudgetExceededError).toBe(true);
    expect((caught as Error).message).toContain("2097152-code-unit attribute text");
  });

  it("requires each configured island fallback exactly once", async () => {
    const drain = async () => {
      for await (const _ of renderTerminal.run(values([{ ...node(), document: { type: "document", children: [] } }]) as never, { interactivity } as never, context()) as AsyncIterable<unknown>) { /* drain */ }
    };
    await expectRejects(drain(), /fallback id.*0 matches/);
  });

  it("does not count removed script or style elements as island fallbacks", async () => {
    const scripted = { ...node(), document: { type: "document", children: [
      { type: "raw_block", format: "html", value: "<script id=\"fallback\">bad()</script>" },
    ] } } as ContentNode;
    const drain = async () => {
      for await (const _ of renderTerminal.run(values([scripted]) as never, { interactivity } as never, context()) as AsyncIterable<unknown>) { /* drain */ }
    };
    await expectRejects(drain(), /fallback id.*0 matches/);
  });

  it("snapshots hostile content without invoking accessors and strips presentation controls", async () => {
    const getter = { ...node() } as Record<string, unknown>;
    Object.defineProperty(getter, "route", { enumerable: true, get: () => { throw new Error("must not run"); } });
    const drain = async (input: unknown) => {
      for await (const _ of renderTerminal.run(values([input]) as never, {} as never, context()) as AsyncIterable<unknown>) { /* drain */ }
    };
    await expectRejects(drain(getter), /accessor/);
    await expectRejects(drain(new Proxy(node(), {})), /descriptor-safe JSON/);

    const controlled = { ...node(), assetRefs: [], document: { type: "document", children: [
      { type: "text", value: "before\roverwrite\u202Eafter\u2066" },
    ] } } as ContentNode;
    const results: TerminalBuffer[] = [];
    for await (const item of renderTerminal.run(values([controlled]) as never, {} as never, context()) as AsyncIterable<TerminalBuffer>) results.push(item);
    expect(results[0]!.text).toBe("before\noverwriteafter\n");
    const rawFormat = { ...node(), assetRefs: [], document: { type: "document", children: [
      { type: "raw_block", format: "ht\u001bml\u202E", value: "ignored" },
    ] } } as ContentNode;
    const rawResults: TerminalBuffer[] = [];
    for await (const item of renderTerminal.run(values([rawFormat]) as never, {} as never, context()) as AsyncIterable<TerminalBuffer>) rawResults.push(item);
    expectMatchObject(rawResults[0]!.degradations[0], { format: "html" });
    expect(/[\u001b\u202e]/.test(rawResults[0]!.degradations[0]!.message)).toBe(false);
  });

  it("binds output provenance to style and terminal bytes", async () => {
    const plain: TerminalBuffer[] = [];
    const styled: TerminalBuffer[] = [];
    for await (const item of renderTerminal.run(values([node()]) as never, {} as never, context()) as AsyncIterable<TerminalBuffer>) plain.push(item);
    for await (const item of renderTerminal.run(values([node()]) as never, { style: theme } as never, context()) as AsyncIterable<TerminalBuffer>) styled.push(item);
    expect(styled[0]!.text).not.toBe(plain[0]!.text);
    expect(styled[0]!.revision).not.toBe(plain[0]!.revision);
    expect(styled[0]!.provenance).toEqual(plain[0]!.provenance);
    const plainArtifact = await packageTerminal.run(values(plain) as never, {} as never, context()) as any;
    const styledArtifact = await packageTerminal.run(values(styled) as never, {} as never, context()) as any;
    expect(styledArtifact.manifest.buildId).not.toBe(plainArtifact.manifest.buildId);
  });
});

describe("package-terminal stage", () => {
  it("packages ANSI and canonical degradation evidence without I/O", async () => {
    const rendered: TerminalBuffer[] = [];
    for await (const item of renderTerminal.run(values([node()]) as never, { style: theme, interactivity } as never, context()) as AsyncIterable<TerminalBuffer>) rendered.push(item);
    const artifact = await packageTerminal.run(values(rendered) as never, { root: "terminal" } as never, context()) as any;
    expect(Object.keys(artifact.files)).toEqual([
      "terminal/blog/hello.html.ansi",
      "terminal/blog/hello.html.degradations.json",
    ]);
    expect(new TextDecoder().decode(artifact.files["terminal/blog/hello.html.ansi"])).toBe(rendered[0]!.text);
    expect(JSON.parse(new TextDecoder().decode(artifact.files["terminal/blog/hello.html.degradations.json"]))).toEqual(rendered[0]!.degradations);
    expect(artifact.manifest.routes[0].target.path).toBe("terminal/blog/hello.html.ansi");
  });

  it("rejects duplicate routes and unsafe roots", async () => {
    const buffer: TerminalBuffer = {
      route: "/same", text: "x", usedStyle: [], usedAssets: [], degradations: [],
      revision: REV, provenance: PROVENANCE,
    };
    await expectRejects(packageTerminal.run(values([buffer, buffer]) as never, {} as never, context()), /duplicate route/);
    await expectRejects(packageTerminal.run(values([buffer]) as never, { root: "../escape" } as never, context()), /root/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, route: "/../escape" }]) as never, {} as never, context()), /unsafe/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, route: "/CON" }]) as never, {} as never, context()), /unsafe portable path/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, route: "/trail." }]) as never, {} as never, context()), /unsafe portable path/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, route: `/${"x".repeat(240)}` }]) as never, {} as never, context()), /unsafe portable path/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, route: "/Same" }, { ...buffer, route: "/same" }]) as never, {} as never, context()), /portable path collision/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, route: "/foo" }, { ...buffer, route: "/foo.ansi/bar" }]) as never, {} as never, context()), /portable path collision/);
    await expectRejects(packageTerminal.run(values([buffer]) as never, { root: "NUL" } as never, context()), /unsafe portable path/);
    const longRoot = Array(10).fill("r".repeat(203)).join("/");
    await expectRejects(packageTerminal.run(values([buffer]) as never, { root: longRoot } as never, context()), /2048-character/);
    await expectRejects(packageTerminal.run(values([buffer]) as never, { extra: true } as never, context()), /unknown/);
  });

  it("snapshots hostile buffers and enforces per-file limits before packaging", async () => {
    const buffer: TerminalBuffer = {
      route: "/safe", text: "x", usedStyle: [], usedAssets: [], degradations: [],
      revision: REV, provenance: PROVENANCE,
    };
    const hostile: any = { ...buffer, degradations: [{ code: "raw-node-dropped", format: "html", nodePath: [], message: "x" }] };
    Object.defineProperty(hostile.degradations[0], "toJSON", { enumerable: true, value: () => { throw new Error("must not run"); } });
    await expectRejects(packageTerminal.run(values([hostile]) as never, {} as never, context()), /descriptor-safe JSON/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, text: "x".repeat(8_388_609) }]) as never, {} as never, context()), /8 MiB limit/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, usedStyle: [3] }]) as never, {} as never, context()), /usedStyle/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, usedAssets: ["bad"] }]) as never, {} as never, context()), /usedAssets/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, degradations: [{ code: "unknown", message: "x" }] }]) as never, {} as never, context()), /code is unknown/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, provenance: { ...buffer.provenance, revision: "bad" } }]) as never, {} as never, context()), /revision is invalid/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, provenance: { contributors: PROVENANCE.contributors, revision: REV } }]) as never, {} as never, context()), /not canonical/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, text: "safe\u001b]52;c;bad\u0007" }]) as never, {} as never, context()), /non-SGR/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, text: "safe\rspoof" }]) as never, {} as never, context()), /presentation controls/);
    await expectRejects(packageTerminal.run(values([{ ...buffer, text: "\ud800" }]) as never, {} as never, context()), /malformed Unicode/);
    let diagnostic = "";
    try {
      await packageTerminal.run(values([{ ...buffer, route: `/${"x".repeat(5_000)}\u001b\u202e` }]) as never, {} as never, context());
    } catch (error) {
      diagnostic = (error as Error).message;
    }
    expect(diagnostic.length).toBeLessThan(512);
    expect(/unsafe route/.test(diagnostic)).toBe(true);
    expect(/[\u001b\u202e]/.test(diagnostic)).toBe(false);
  });

  it("supports an empty default-root artifact", async () => {
    const artifact = await packageTerminal.run(values([]) as never, {} as never, context()) as any;
    expect(artifact.files).toEqual({});
    expect(artifact.manifest.routes).toEqual([]);
  });
});

it("renders inert canonical fences and rejects unknown or wrongly typed metadata", async () => {
 const consume=async (fence:unknown) => {
  const input={...node(),assetRefs:[],document:{type:"document",children:[fence]}};
  const result:TerminalBuffer[]=[];
  for await (const item of renderTerminal.run(values([input]) as never,{style:emptyStyleDocument()} as never,context()) as AsyncIterable<TerminalBuffer>) result.push(item);
  return result[0]!;
 };
 const fence={type:"fenced_block",name:"C++",info:"C++ <script>",value:"x\u001b[31m\n"};
 const result=await consume(fence);
 expect(result.text).toContain("x[31m");
 expect(result.text).not.toContain("\u001b");
 expect(result.text).not.toContain("<script>");
 expect((await consume({...fence,name:null,info:null,value:""})).text).toBeDefined();
 for (const [name,info] of [["ts","ts\u00a0linenos"],["ts","ts\ufefflinenos"],["ts","ts\nlinenos"],["lang&#32;meta","lang&#32;meta"],["x\\!","x\\!"],["𝒳","𝒳  metadata"]]) {
  const accepted=await consume({...fence,name,info,value:"x\n"});
  expect(accepted.text).toContain("x"); expect(accepted.text).not.toContain(info!);
 }
 for (const bad of [{...fence,name:"other"},{...fence,name:"",info:null},{...fence,info:" C++ <script> "},{...fence,info:""},{...fence,name:null},{...fence,value:"no LF"},{...fence,info:42},{...fence,name:{}},{...fence,value:null},{...fence,extra:true}]) await expectRejects(consume(bad));
});
