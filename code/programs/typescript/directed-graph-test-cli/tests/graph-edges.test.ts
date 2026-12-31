/**
 * Error paths and ordering rules, added when the package's tests moved into
 * this program and the gate rose to 95 % line and 95 % branch coverage.
 *
 * The ordering tests matter beyond coverage: every renderer promises the same
 * text for the same graph, however the edges were inserted. So each one inserts
 * edges "backwards" and checks the output is sorted anyway.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  EdgeNotFoundError,
  Graph,
  LabeledDirectedGraph,
  NodeNotFoundError,
  toDot,
  toMermaid,
} from "../../../../packages/typescript/directed-graph/src/index.js";

/** The edges, deliberately inserted in reverse alphabetical order. */
const SCRAMBLED: [string, string][] = [
  ["C", "A"],
  ["B", "C"],
  ["B", "A"],
  ["A", "C"],
  ["A", "B"],
];
const SORTED = ["A>B", "A>C", "B>A", "B>C", "C>A"];

/** The "from>to" pairs of a rendering, in the order they appear. */
function pairs(text: string): string[] {
  // DOT quotes the names; Mermaid calls A, B and C n0, n1 and n2.
  const plain = text.replace(/"/g, "").replace(/\bn([0-2])\b/g, (_, i) => "ABC"[Number(i)]);
  return [...plain.matchAll(/([A-C]) --?>(?:\|[^|]*\|)? ?([A-C])/g)].map((m) => `${m[1]}>${m[2]}`);
}

describe("weighted edge errors", () => {
  it("edgeWeight of a missing edge throws EdgeNotFoundError", () => {
    const g = new Graph();
    g.addNode("A");
    expect(() => g.edgeWeight("A", "B")).toThrow(EdgeNotFoundError);
  });

  it("successorsWeighted of a missing node throws NodeNotFoundError", () => {
    expect(() => new Graph().successorsWeighted("A")).toThrow(NodeNotFoundError);
  });

  it("the weight property accepts only numbers", () => {
    const g = new Graph();
    g.addEdge("A", "B");
    expect(() => g.setEdgeProperty("A", "B", "weight", "heavy")).toThrow("must be a number");
    expect(() => g.setEdgeProperty("A", "B", "weight", Number.NaN)).toThrow("must be a number");
    expect(g.edgeWeight("A", "B")).toBe(1);
  });

  it("addEdge rejects a NaN weight", () => {
    expect(() => new Graph().addEdge("A", "B", Number.NaN)).toThrow("Edge weight must be a number");
  });
});

describe("deterministic ordering", () => {
  it("renders an unlabeled graph in sorted order", () => {
    const g = new Graph();
    for (const [from, to] of SCRAMBLED) g.addEdge(from, to);
    expect(pairs(toDot(g))).toEqual(SORTED);
    expect(pairs(toMermaid(g))).toEqual(SORTED);
  });

  it("renders a labeled graph in sorted order", () => {
    const g = new LabeledDirectedGraph();
    for (const [from, to] of SCRAMBLED) g.addEdge(from, to, "go");
    expect(pairs(toDot(g))).toEqual(SORTED);
    expect(pairs(toMermaid(g))).toEqual(SORTED);
  });

  it("sorts labeled edges by source, then target, then label", () => {
    const g = new LabeledDirectedGraph();
    for (const [from, to] of SCRAMBLED) {
      g.addEdge(from, to, "y");
      g.addEdge(from, to, "x");
    }
    expect(g.edges().map((e) => e.join(">"))).toEqual(
      SORTED.flatMap((pair) => [`${pair}>x`, `${pair}>y`]),
    );
  });

  it("an empty label draws a bare arrow", () => {
    const g = new LabeledDirectedGraph();
    g.addEdge("A", "B", "");
    expect(toDot(g)).toContain('"A" -> "B";');
    expect(toMermaid(g)).toContain("n0 --> n1");
  });
});
