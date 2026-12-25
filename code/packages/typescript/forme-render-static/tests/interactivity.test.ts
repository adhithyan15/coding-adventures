import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  collectElementIdCounts,
  prepareInteractivity,
} from "../src/interactivity.js";
import { parseFragment } from "parse5";
import { boundedTreeAdapter } from "../src/bounded-tree-adapter.js";
import { HtmlNodeBudgetExceededError } from "../src/index.js";

const ASSET_ID = "01952c0d-7e63-7000-8000-000000000090";
const SCRIPT_SHA256 = "a".repeat(64);

describe("element ID collection", () => {
  it("counts quoted, unquoted, case-insensitive, and numeric-entity IDs", () => {
    const ids = collectElementIdCounts([
      '<DIV ID="alpha"></DIV>',
      "<p id=beta></p>",
      "<i id='&#x67;amma'></i>",
      "<b id=alpha></b>",
    ].join(""));
    expect([...ids]).toEqual([["alpha", 2], ["beta", 1], ["gamma", 1]]);
  });

  it("ignores comments, raw-text bodies, and detached template content", () => {
    const ids = collectElementIdCounts([
      '<!-- <div id="comment"></div> -->',
      '<script>"<div id=script></div>"</script>',
      '<style>/* <i id=style> */</style>',
      '<textarea><b id=textarea></b></textarea>',
      '<title><b id=title></b></title>',
      '<template><b id=template></b></template>',
      '<main id="real"></main>',
    ].join(""));
    expect([...ids]).toEqual([["real", 1]]);
  });

  it("terminates conservatively on malformed comments and tags", () => {
    expect([...collectElementIdCounts("plain < text")]).toEqual([]);
    expect([...collectElementIdCounts("<!-- never closes <b id=x>")]).toEqual([]);
    expect([...collectElementIdCounts("<!doctype html><main id=x>")]).toEqual([["x", 1]]);
  });

  it("uses browser duplicate-attribute, semicolonless-reference, and tree-construction rules", () => {
    const ids = collectElementIdCounts([
      '<div id="first" id="second"></div>',
      '<i id="&#115;econd"></i>',
      '<select><div id="ignored"></div><option id="option">x</option></select>',
      '<svg><template id="svg-template"><g id="svg-child"></g></template></svg>',
      '<plaintext><b id="not-markup"></b>',
    ].join(""));
    expect([...ids]).toEqual([
      ["first", 1],
      ["second", 1],
      ["option", 1],
      ["svg-template", 1],
      ["svg-child", 1],
    ]);
  });

  it("resolves deeply nested HTML within the default test deadline", () => {
    // Four times the FM06 minimum keeps enough headroom for loaded CI workers.
    const depth = 40_000;
    const decoys = [
      "<!-- <p> -->",
      '<meta data-example="<p>">',
      '<script>"<p>"</script>',
      "<template><p></p></template>",
      "<svg><p></p></svg>",
      "</p>",
    ].join("");
    const html = `${decoys}${"<div>".repeat(depth)}<button id=deep></button>${"</div>".repeat(depth)}`;
    expect([...collectElementIdCounts(html)]).toEqual([["deep", 1]]);
  });

  it("stops a formatting-element reconstruction bomb while parsing", () => {
    // 37 KB that asks for about 4,000,000 elements (2,000 openers that are
    // rebuilt in each of 2,000 paragraphs). The error class is thrown only from
    // inside the parse, so it proves the tree was never completed.
    const openers = Array.from({ length: 2_000 }, (_, i) => `<b id=${i}>`).join("");
    const bomb = `<p>${openers}</p>${"<p>x</p>".repeat(2_000)}`;
    const started = performance.now();
    let caught: unknown;
    try {
      collectElementIdCounts(bomb);
    } catch (error) {
      caught = error;
    }
    const elapsed = performance.now() - started;
    expect(caught instanceof HtmlNodeBudgetExceededError).toBe(true);
    expect((caught as Error).message).toContain("1000000-node traversal budget");
    // Stopping at 1,000,000 nodes takes under a second on its own, and up to
    // about two with coverage on; the bound leaves room for loaded CI workers.
    expect(elapsed < 5_000).toBe(true);
  });

  it("still parses a document just under the node budget", () => {
    // The walk counts the fragment root too, so 999,999 elements is the most.
    const atBudget = `${"<br>".repeat(999_998)}<br id=last>`;
    expect([...collectElementIdCounts(atBudget)]).toEqual([["last", 1]]);
    let caught: unknown;
    try {
      collectElementIdCounts("<br>".repeat(1_000_001));
    } catch (error) {
      caught = error;
    }
    expect(caught instanceof HtmlNodeBudgetExceededError).toBe(true);
  });

  it("charges elements, clones, text and comments, but not merged text", () => {
    // [markup, the exact number of nodes it creates]. A small budget keeps the
    // boundary cheap; production passes 1,000,000.
    const cases: ReadonlyArray<readonly [string, number]> = [
      ["<br><br><br>", 3],
      ["<br>x<br>y", 4],
      ["<!--a--><!--b-->", 2],
      ["<template><br></template>", 2],
      ["a</x>b</x>c", 1], // ignored end tags: three text tokens, one node
      ["<table>a<tr></tr></table>", 4], // text moved in front of the table
      ["<table><br>a</x>b</table>", 3], // ...and merged there
      ["<p><b>1</p><p>2", 6], // the unclosed <b> is rebuilt in the second <p>
      ["<b><p>x</b>", 4], // the adoption agency clones <b> into the <p>
    ];
    for (const [html, nodes] of cases) {
      parseFragment(html, { treeAdapter: boundedTreeAdapter(nodes) });
      let caught: unknown;
      try {
        parseFragment(html, { treeAdapter: boundedTreeAdapter(nodes - 1) });
      } catch (error) {
        caught = error;
      }
      expect(caught instanceof HtmlNodeBudgetExceededError).toBe(true);
    }
    // createTextNode is part of the interface but the parser never calls it, so
    // call it directly: the first three calls use the scaffold allowance.
    const adapter = boundedTreeAdapter(0);
    for (let i = 0; i < 3; i++) adapter.createTextNode("allowed");
    expect(() => adapter.createTextNode("x")).toThrow();
  });

  it("searches a rebuilt tag's attributes once, not once per clone", () => {
    // 20,000 attributes on a <b> that is rebuilt 100,000 times: searching every
    // clone's list would be 2,000,000,000 comparisons.
    const attrs = Array.from({ length: 20_000 }, (_, i) => `a${i}`).join(" ");
    const html = `<p><b ${attrs} id=k></p>${"<p>x</p>".repeat(100_000)}`;
    const started = performance.now();
    expect([...collectElementIdCounts(html)]).toEqual([["k", 100_001]]);
    expect(performance.now() - started < 5_000).toBe(true);
  });

  it("keeps tree construction across malformed and foreign-content scope changes", () => {
    // Each row is [markup, the element IDs found, in document order]. These are
    // the answers parse5 7.3.0 gave, so a parser upgrade cannot change them
    // silently.
    const cases: ReadonlyArray<readonly [string, ReadonlyArray<readonly [string, number]>]> = [
      ["</p><div id=after-malformed-p></div>", [["after-malformed-p", 1]]],
      ["<p id=outer><button><p id=inner></button></p>", [["outer", 1], ["inner", 1]]],
      ["<template><p id=detached></template><main id=active>", [["active", 1]]],
      ["<svg><title><p id=html-integration></p></title><g id=svg></g></svg>", [["html-integration", 1], ["svg", 1]]],
      ["<math><mtext><p id=math-integration></p></mtext><mi id=math></mi></math>", [["math-integration", 1], ["math", 1]]],
      ['<p id=outer><math><annotation-xml encoding="text/html"></p><svg id=k></math><td id=g></annotation-xml></math><span id=tail>', [["outer", 1], ["k", 1], ["tail", 1]]],
      ["<table><p id=fostered><tr><td id=cell></table>", [["fostered", 1], ["cell", 1]]],
    ];
    for (const [html, expected] of cases) {
      expect([...collectElementIdCounts(html)]).toEqual(expected);
    }
  });
});

describe("interactivity composition config", () => {
  const emptyDocument = {
    kind: "Interactivity",
    version: 1,
    state: [],
    bindings: [],
    handlers: [],
    islands: [],
  };

  it("accepts empty defaults and snapshots validated route documents", () => {
    expect(prepareInteractivity(undefined, undefined).byRoute.size).toBe(0);
    const prepared = prepareInteractivity(
      [{ route: "/a", document: emptyDocument }],
      [{ packageName: "@example/island", export: "enhance", assetId: ASSET_ID, sha256: SCRIPT_SHA256 }],
    );
    expect(prepared.byRoute.get("/a")).toEqual(emptyDocument);
    expect(prepared.modules.size).toBe(1);
  });

  it("rejects hostile array and object shapes without invoking accessors", () => {
    expect(() => prepareInteractivity(new Proxy([], {}), [])).toThrow(/must be an array/);
    const sparse = new Array(1);
    expect(() => prepareInteractivity(sparse, [])).toThrow(/sparse/);
    const decorated: unknown[] = [];
    Object.defineProperty(decorated, "hidden", { value: true });
    expect(() => prepareInteractivity(decorated, [])).toThrow(/hidden is unknown/);
    const accessor = { route: "/a", document: emptyDocument };
    Object.defineProperty(accessor, "route", { get: () => "/trap", enumerable: true });
    expect(() => prepareInteractivity([accessor], [])).toThrow(/must not be an accessor/);
    const symbol = { route: "/a", document: emptyDocument, [Symbol("x")]: true };
    expect(() => prepareInteractivity([symbol], [])).toThrow(/symbol keys/);
    expect(() => prepareInteractivity([new (class Entry {})()], [])).toThrow(/plain object/);
    expect(() => prepareInteractivity([{ route: "/a", document: emptyDocument, extra: true }], []))
      .toThrow(/extra is unknown/);
    const hidden = { route: "/a", document: emptyDocument };
    Object.defineProperty(hidden, "extra", { value: true });
    expect(() => prepareInteractivity([hidden], [])).toThrow(/extra is unknown/);
  });

  it("rejects ambiguous routes and malformed module identities", () => {
    expect(() => prepareInteractivity([
      { route: "/a", document: emptyDocument },
      { route: "/a", document: emptyDocument },
    ], [])).toThrow(/duplicate interactivity route/);
    expect(() => prepareInteractivity([{ route: "relative", document: emptyDocument }], []))
      .toThrow(/root-relative route/);
    expect(() => prepareInteractivity([], [{ packageName: "Bad Name", export: "enhance", assetId: ASSET_ID, sha256: SCRIPT_SHA256 }]))
      .toThrow(/packageName is invalid/);
    expect(() => prepareInteractivity([], [{ packageName: "good", export: "bad-export", assetId: ASSET_ID, sha256: SCRIPT_SHA256 }]))
      .toThrow(/export is invalid/);
    expect(() => prepareInteractivity([], [{ packageName: "good", export: "enhance", assetId: "bad", sha256: SCRIPT_SHA256 }]))
      .toThrow(/UUIDv7/);
    expect(() => prepareInteractivity([], [{ packageName: "good", export: "enhance", assetId: ASSET_ID, sha256: "bad" }]))
      .toThrow(/sha256/);
  });
});
