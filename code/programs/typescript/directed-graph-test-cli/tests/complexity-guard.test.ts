/**
 * complexity-guard.test.ts -- checks of the work, made without the package's help
 * ==============================================================================
 *
 * The step-meter tests (hardening*.test.ts) count the steps the package
 * REPORTS. A package that did quadratic work outside its meter calls would
 * pass them. A security review showed exactly that: rewriting the traversal
 * with `queue.shift()` and an `Array.includes` "seen" check (quadratic), or
 * measuring a long name again in every table cell, left every meter test
 * green.
 *
 * So this file checks the work from outside, in two independent ways:
 *
 *   1. SOURCE GUARD. The package's source may not call the array methods that
 *      scan or shift a whole array (`shift`, `unshift`, `includes`, `indexOf`,
 *      `lastIndexOf`, `splice`, `find`, `findIndex`): each is O(length), so in
 *      a loop over the graph it makes the loop quadratic. And in the ASCII
 *      table, text is measured (`width`, `extraUtf8Bytes`, `utf8Length`) only
 *      inside the one memoised `size` function, before the table is built.
 *
 *   2. RENDER BUDGET, ON THE CLOCK. Escaping a pair's labels is checked
 *      against the budget piece by piece, so refusing a huge label set takes
 *      time proportional to the budget, not to the labels.
 *
 * Each guard has a negative control: it is shown to catch the very rewrite it
 * exists to catch.
 */

import { readFileSync } from "node:fs";
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  InvalidOptionError,
  LabeledDirectedGraph,
  OutputLimitExceededError,
  Graph,
  toDot,
  toMermaid,
} from "@coding-adventures/directed-graph/src/index.js";

const SRC = new URL("../../../../packages/typescript/directed-graph/src/", import.meta.url);
const FILES = ["errors.ts", "graph.ts", "index.ts", "input.ts", "labeled-graph.ts", "text.ts", "visualization.ts"];

/** The source with comments removed, so prose may name what code may not. */
function code(text: string): string {
  return text.replace(/\/\*[\s\S]*?\*\//g, "").replace(/(^|[^:\\])\/\/.*$/gm, "$1");
}

const LINEAR = /\.(shift|unshift|includes|indexOf|lastIndexOf|splice|find|findIndex)\(/g;

/** Every banned call in `text`, as "method" strings. */
function linearScans(text: string): string[] {
  return [...code(text).matchAll(LINEAR)].map((m) => m[1]);
}

/** The measuring half of `layOutTable` (before its first output line is
 * built), with the memoised `size` function cut out. */
function measuringPhase(text: string): string {
  const start = text.indexOf("function layOutTable(");
  const built = text.indexOf("const lines: string[] = [];", start);
  if (start < 0 || built < 0) throw new Error("layOutTable's shape changed: update this guard");
  const body = code(text.slice(start, built));
  const sizeStart = body.indexOf("const size = ");
  const sizeEnd = body.indexOf("\n  };", sizeStart);
  if (sizeStart < 0 || sizeEnd < 0) throw new Error("the memoised size() is gone: update this guard");
  return body.slice(0, sizeStart) + body.slice(sizeEnd + 5);
}

const MEASURE = /\b(width|extraUtf8Bytes|utf8Length)\(/g;
const measuresOutsideSize = (text: string): string[] =>
  [...measuringPhase(text).matchAll(MEASURE)].map((m) => m[1]);

describe("source guard: no whole-array scans", () => {
  for (const file of FILES) {
    it(`${file} calls no shift, includes, indexOf, splice or find`, () => {
      expect(linearScans(readFileSync(new URL(file, SRC), "utf8"))).toEqual([]);
    });
  }

  it("catches the quadratic rewrite a review used to defeat the meter (negative control)", () => {
    const rewrite = `
      const queue = [...start];
      while (queue.length > 0) {
        const node = queue.shift();
        if (!seen.includes(node)) seen.push(node);
      }`;
    expect(linearScans(rewrite)).toEqual(["shift", "includes"]);
    // ... and ignores the same words in a comment.
    expect(linearScans("// queue.shift() would be quadratic\n/* a.includes(b) */")).toEqual([]);
  });
});

describe("source guard: the ASCII table measures each string once", () => {
  const visualization = readFileSync(new URL("visualization.ts", SRC), "utf8");

  it("measures text only inside the memoised size()", () => {
    expect(measuresOutsideSize(visualization)).toEqual([]);
  });

  it("catches measuring every cell again (negative control)", () => {
    const rewrite = visualization.replace(
      "const excess = (text: string): number => size(text).extra;",
      "const excess = (text: string): number => extraUtf8Bytes(text);",
    );
    expect(rewrite).not.toBe(visualization);
    expect(measuresOutsideSize(rewrite)).toEqual(["extraUtf8Bytes"]);
  });

  it("fails loudly if the table code is reshaped, rather than passing vacuously", () => {
    expect(() => measuresOutsideSize("function nothing() {}")).toThrow("update this guard");
  });
});

describe("render budget: a huge label set is refused before it is escaped", () => {
  /** A labeled graph with `count` labels on one pair, each `per` quotes. */
  function quotes(count: number, per: number): LabeledDirectedGraph {
    const g = new LabeledDirectedGraph();
    for (let i = 0; i < count; i++) g.addEdge("a", "b", '"'.repeat(per) + i);
    return g;
  }

  /** Milliseconds `run` takes, best of three. */
  function time(run: () => void): number {
    let best = Infinity;
    for (let i = 0; i < 3; i++) {
      const start = performance.now();
      run();
      best = Math.min(best, performance.now() - start);
    }
    return best;
  }

  const refuse = (render: () => string) => (): void => {
    expect(render).toThrow(OutputLimitExceededError);
  };

  it("refuses at a small budget far faster than it renders the same graph", () => {
    // Before the fix, refusing cost as much as rendering: every label was
    // escaped before the budget was looked at. Now refusing costs the
    // canonical sort of the edges and a few escaped labels. Both timings are
    // taken on the same graph, back to back, so machine speed cancels out.
    const g = quotes(20_000, 248);
    for (const render of [toDot, toMermaid]) {
      const refused = time(refuse(() => render(g, { maxOutputBytes: 1024 })));
      const rendered = time(() => {
        render(g, { maxOutputBytes: 256 * 1024 * 1024 });
      });
      expect(refused).toBeLessThan(rendered / 2);
    }
  });

  it("still renders every label when they fit", () => {
    const g = quotes(3, 1);
    expect(toDot(g)).toContain('[label="\\"0, \\"1, \\"2"]');
    expect(toMermaid(g)).toContain('|"#34;0#44; #34;1#44; #34;2"|');
  });
});

describe("render options: bounded, well-formed text", () => {
  const g = new Graph();
  g.addNode("a");

  it("refuses a graph name or attribute value with a lone surrogate", () => {
    expect(() => toDot(g, { name: "x\ud800" })).toThrow(InvalidOptionError);
    expect(() => toDot(g, { nodeAttrs: new Map([["a", { label: "\udc00" }]]) })).toThrow(InvalidOptionError);
  });

  it("refuses one over 4096 bytes, and accepts exactly 4096", () => {
    expect(() => toDot(g, { name: "x".repeat(4097) })).toThrow(InvalidOptionError);
    expect(() => toDot(g, { name: "é".repeat(2049) })).toThrow(InvalidOptionError);
    expect(toDot(g, { name: "x".repeat(4096) })).toContain("x".repeat(4096));
    expect(() => toDot(g, { nodeAttrs: new Map([["a", { label: "x".repeat(4097) }]]) })).toThrow(InvalidOptionError);
    expect(toDot(g, { nodeAttrs: new Map([["a", { label: "x".repeat(4096) }]]) })).toContain("x".repeat(4096));
  });
});
