/**
 * fault-injection.test.ts -- every input, attacked
 * ================================================
 *
 * TypeScript's types are gone at run time. A caller -- or an attacker who
 * controls part of a caller's data -- can hand the graph anything: a number
 * where a name goes, a getter that throws, a getter that answers differently
 * the second time it is read, a Proxy whose every trap throws, an iterable
 * that never ends. This file hands every public entry point each of those
 * and checks three promises:
 *
 *   1. CLOSED ERRORS. A call either returns, or throws a DirectedGraphError
 *      with one of the contract's codes. Never a TypeError, a RangeError, a
 *      caller's own exception, or a hang.
 *
 *   2. NOTHING CHANGES ON REFUSAL. When a call throws, the graph reads back
 *      exactly as it did before (`snapshot`).
 *
 *   3. READ ONCE (no check-then-use gap, CWE-367). The graph reads each part
 *      of a caller's input once, validates that copy, and stores that copy.
 *      A getter that returns a valid value when checked and a hostile one
 *      when stored ("flip") must not get a hostile value in.
 *
 * How a fault is planted, in one picture:
 *
 *     caller's object          what the graph sees
 *     ───────────────          ───────────────────
 *     { get k() { throw } }  → reading k throws        → DG error, unchanged
 *     { get k() { flip } }   → "ok", then {evil}       → stores "ok" or refuses
 *     new Proxy({}, throwAll)→ every trap throws       → DG error, unchanged
 *     endless iterator       → yields forever          → DG error, bounded
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import {
  DirectedGraphError,
  Graph,
  GraphErrorCode,
  LabeledDirectedGraph,
  toAsciiTable,
  toDot,
  toMermaid,
} from "@coding-adventures/directed-graph/src/index.js";

// ---------------------------------------------------------------------------
// The fault kit
// ---------------------------------------------------------------------------

/** The error a planted fault throws: never a DirectedGraphError. */
class Planted extends Error {}

/** A Proxy whose every trap throws. */
function throwingProxy<T extends object>(target: T): T {
  const fail = (): never => {
    throw new Planted("trap");
  };
  return new Proxy(target, {
    get: fail,
    has: fail,
    ownKeys: fail,
    getOwnPropertyDescriptor: fail,
    getPrototypeOf: fail,
    apply: fail,
    construct: fail,
  });
}

/** An object whose `key` getter throws. */
function throwingGetter(key: string): object {
  return Object.defineProperty({}, key, {
    enumerable: true,
    get() {
      throw new Planted("getter");
    },
  });
}

/** A value read through a getter: `first` on the first read, then `later`.
 * `reads()` says how many times it was read. */
function flipping<T, U>(first: T, later: U): { holder: (key: string) => object; reads: () => number } {
  let reads = 0;
  return {
    holder: (key: string) =>
      Object.defineProperty({}, key, {
        enumerable: true,
        get() {
          reads += 1;
          return reads === 1 ? first : later;
        },
      }),
    reads: () => reads,
  };
}

/** A [key, value] pair whose elements flip after the first read. */
function flippingPair(key: string, first: unknown, later: unknown): unknown[] {
  let reads = 0;
  const pair: unknown[] = [key, undefined];
  Object.defineProperty(pair, 1, {
    enumerable: true,
    get() {
      reads += 1;
      return reads === 1 ? first : later;
    },
  });
  return pair;
}

/** An iterable that yields names forever -- or, with `throwAt`, throws then.
 * It trips a guard after a million yields so a broken graph fails the test
 * rather than hanging it. */
function endless(throwAt?: number): Iterable<string> {
  return {
    [Symbol.iterator]() {
      let i = 0;
      return {
        next(): IteratorResult<string> {
          i += 1;
          if (throwAt !== undefined && i === throwAt) throw new Planted("iterator");
          if (i > 1_000_000) throw new Planted("guard: the graph read a million names");
          return { done: false, value: `n${i}` };
        },
      };
    },
  };
}

/** Values of every JavaScript type, for "wrong type" faults. */
const WRONG_TYPES: unknown[] = [
  undefined, null, 0, -0, Number.NaN, Number.POSITIVE_INFINITY, 1n, Symbol("s"),
  {}, [], () => "a", new String("a"), Object.create(null), true,
  throwingProxy({}), throwingProxy([]),
];

/** Everything a caller can observe about a plain graph. */
function snapshot(g: Graph): string {
  return JSON.stringify({
    nodes: g.nodes().map((n) => [n, g.nodePropertyList(n)]),
    edges: g.edgesWeighted().map(([a, b, w]) => [a, b, w, g.edgePropertyList(a, b)]),
    graph: g.graphPropertyList(),
  });
}

function labeledSnapshot(g: LabeledDirectedGraph): string {
  return JSON.stringify({ nodes: g.nodes(), edges: g.edges() });
}

/** What happened: "ok", a contract code, or a description of a broken
 * promise (any other throw). */
function outcome(run: () => unknown): string {
  try {
    run();
    return "ok";
  } catch (error) {
    if (error instanceof DirectedGraphError && Object.values(GraphErrorCode).includes(error.code)) {
      return error.code;
    }
    const kind = error instanceof Error ? error.constructor.name : typeof error;
    return `BROKEN: threw ${kind}: ${error instanceof Error ? error.message : String(error)}`;
  }
}

/** Runs `op` against a fresh standard graph and returns the broken promises:
 * an undocumented throw, or a change despite a refusal. */
function attack(op: (g: Graph) => unknown): string[] {
  const g = new Graph();
  g.addEdge("a", "b", 2, { k: "v" });
  g.setGraphProperty("title", "t");
  const before = snapshot(g);
  const result = outcome(() => op(g));
  const problems: string[] = [];
  if (result.startsWith("BROKEN")) problems.push(result);
  if (result !== "ok" && snapshot(g) !== before) problems.push(`changed despite ${result}`);
  // Whatever happened, the graph must still read back cleanly.
  const after = outcome(() => snapshot(g));
  if (after !== "ok") problems.push(`unreadable afterwards: ${after}`);
  return problems;
}

// ---------------------------------------------------------------------------
// The kit can fail (negative controls)
// ---------------------------------------------------------------------------

describe("the fault kit itself", () => {
  it("reports a non-contract throw and a change despite a refusal", () => {
    expect(attack(() => {
      throw new TypeError("x");
    })).toEqual(["BROKEN: threw TypeError: x"]);
    expect(attack((g) => {
      g.addNode("zzz");
      new Graph().removeNode("missing");
    })).toEqual(["changed despite DG-008"]);
    expect(attack((g) => g.addNode("fine"))).toEqual([]);
  });

  it("plants faults that really fire", () => {
    expect(outcome(() => Object.keys(throwingProxy({})))).toContain("Planted");
    expect(outcome(() => (throwingGetter("k") as Record<string, unknown>).k)).toContain("Planted");
    const f = flipping("ok", {});
    const h = f.holder("k") as Record<string, unknown>;
    expect([h.k, typeof h.k, f.reads()]).toEqual(["ok", "object", 2]);
    expect(outcome(() => Array.from(endless(3)))).toContain("iterator");
  });
});

// ---------------------------------------------------------------------------
// Names, weights and labels
// ---------------------------------------------------------------------------

describe("faults in names, weights and labels", () => {
  it("a name of any wrong type is refused, at every operation that takes one", () => {
    for (const bad of WRONG_TYPES) {
      const name = bad as string;
      for (const op of [
        (g: Graph) => g.addNode(name),
        (g: Graph) => g.addEdge(name, "a"),
        (g: Graph) => g.addEdge("a", name),
        (g: Graph) => g.removeNode(name),
        (g: Graph) => g.removeEdge(name, "b"),
        (g: Graph) => g.hasNode(name),
        (g: Graph) => g.hasEdge("a", name),
        (g: Graph) => g.successors(name),
        (g: Graph) => g.predecessors(name),
        (g: Graph) => g.transitiveClosure(name),
        (g: Graph) => g.transitiveDependents(name),
        (g: Graph) => g.nodeProperties(name),
        (g: Graph) => g.setNodeProperty(name, "k", 1),
        (g: Graph) => g.edgeWeight(name, "b"),
      ]) {
        expect(attack(op)).toEqual([]);
      }
    }
  });

  it("a weight of any wrong type is refused", () => {
    for (const bad of WRONG_TYPES) {
      expect(attack((g) => g.addEdge("a", "c", bad as number))).toEqual([]);
      expect(attack((g) => g.setEdgeProperty("a", "b", "weight", bad as number))).toEqual([]);
    }
  });

  it("a label of any wrong type is refused, and the labeled graph is unchanged", () => {
    for (const bad of WRONG_TYPES) {
      const lg = new LabeledDirectedGraph();
      lg.addEdge("a", "b", "x");
      const before = labeledSnapshot(lg);
      const result = outcome(() => lg.addEdge("a", "b", bad as string));
      expect(result.startsWith("BROKEN")).toBe(false);
      expect(labeledSnapshot(lg)).toBe(before);
      expect(outcome(() => lg.successors("a", bad as string)).startsWith("BROKEN")).toBe(false);
    }
  });
});

// ---------------------------------------------------------------------------
// Properties
// ---------------------------------------------------------------------------

describe("faults in properties", () => {
  it("a property input of any wrong type is refused", () => {
    for (const bad of WRONG_TYPES) {
      // `[]` and `undefined` are fine (no properties); every other entry,
      // the throwing Proxies included, must be refused or accepted cleanly.
      if (bad === undefined) continue;
      expect(attack((g) => g.addNode("c", bad as never))).toEqual([]);
      expect(attack((g) => g.addEdge("a", "c", 1, bad as never))).toEqual([]);
    }
  });

  it("a getter that throws is refused as a property error", () => {
    expect(attack((g) => g.addNode("c", throwingGetter("k") as never))).toEqual([]);
    expect(attack((g) => g.addEdge("a", "c", 1, throwingGetter("k") as never))).toEqual([]);
    expect(attack((g) => g.addNode("c", throwingProxy({ k: 1 }) as never))).toEqual([]);
    expect(attack((g) => g.addNode("c", [throwingProxy(["k", 1])] as never))).toEqual([]);
  });

  it("a value that flips after it is checked cannot get in (CWE-367)", () => {
    for (const hostile of [{ evil: true }, Number.NaN, "\ud800", "x".repeat(10_000), () => 1]) {
      // As an object property.
      const f = flipping("ok", hostile);
      const g = new Graph();
      const result = outcome(() => g.addNode("c", f.holder("k") as never));
      expect(result.startsWith("BROKEN")).toBe(false);
      if (result === "ok") expect(g.nodePropertyList("c")).toEqual([["k", "ok"]]);
      expect(f.reads()).toBeLessThanOrEqual(1);

      // As a [key, value] pair.
      const g2 = new Graph();
      const result2 = outcome(() => g2.addEdge("a", "b", 1, [flippingPair("k", "ok", hostile)] as never));
      expect(result2.startsWith("BROKEN")).toBe(false);
      if (result2 === "ok") expect(g2.edgePropertyList("a", "b")).toEqual([["k", "ok"], ["weight", 1]]);
    }
  });

  it("a list far longer than maxProperties is refused without walking it", () => {
    // A sparse array claims 2^32 - 1 entries; walking it would take minutes.
    const huge: unknown[] = [];
    huge.length = 2 ** 32 - 1;
    expect(attack((g) => g.addNode("c", huge as never))).toEqual([]);
    const lying = new Proxy([] as unknown[], {
      get(target, key) {
        if (key === "length") return 2 ** 32 - 1;
        return Reflect.get(target, key);
      },
    });
    expect(attack((g) => g.addNode("c", lying as never))).toEqual([]);
  });

  it("a symbol key is not a property; a bag that is not a plain object is refused", () => {
    const g = new Graph();
    const input: Record<string | symbol, unknown> = { own: 2 };
    input[Symbol("s")] = 1;
    g.addNode("c", input as never);
    expect(g.nodePropertyList("c")).toEqual([["own", 2]]);
    // An inherited key, a Map or a String object would be misread (a Map
    // stored nothing, "hi" stored "0" and "1"), so each is refused.
    for (const bag of [Object.create({ inherited: 1 }), new Map([["k", 1]]), new String("hi"), new (class Bag {})()]) {
      expect(attack((h) => h.addNode("d", bag as never))).toEqual([]);
      expect(outcome(() => new Graph().addNode("d", bag as never))).toBe("DG-005");
    }
    const bare = Object.create(null) as Record<string, unknown>;
    bare.k = 1;
    g.addNode("e", bare as never);
    expect(g.nodePropertyList("e")).toEqual([["k", 1]]);
  });
});

// ---------------------------------------------------------------------------
// Constructor options and limits
// ---------------------------------------------------------------------------

describe("faults in constructor options", () => {
  it("options and limits of any wrong type are refused or ignored, never crash", () => {
    for (const bad of WRONG_TYPES) {
      for (const make of [
        () => new Graph(bad as never),
        () => new Graph({ limits: bad as never }),
        () => new Graph({ limits: { maxNodes: bad as number } }),
        () => new LabeledDirectedGraph({ limits: bad as never }),
      ]) {
        expect(outcome(make).startsWith("BROKEN")).toBe(false);
      }
    }
  });

  it("a getter that throws in options or limits is refused", () => {
    expect(outcome(() => new Graph(throwingGetter("limits") as never))).toBe("DG-001");
    expect(outcome(() => new Graph({ limits: throwingGetter("maxNodes") as never }))).toBe("DG-001");
    expect(outcome(() => new Graph({ limits: throwingProxy({}) as never }))).toBe("DG-001");
    expect(outcome(() => new LabeledDirectedGraph(throwingProxy({}) as never))).toBe("DG-001");
  });

  it("a limit that flips after it is checked cannot get in", () => {
    const f = flipping(10, -1);
    const g = new Graph({ limits: f.holder("maxNodes") as never });
    expect(g.limits.maxNodes).toBe(10);
    expect(f.reads()).toBe(1);
  });

  it("a meter that throws does not change what the graph does", () => {
    const g = new Graph({ meter: () => { throw new Planted("meter"); } });
    g.addEdge("a", "b");
    expect(outcome(() => g.topologicalSort())).toBe("ok");
    expect(g.topologicalSort()).toEqual(["a", "b"]);
    expect([...g.affectedNodes(["a"])]).toEqual(["a"]);
  });
});

// ---------------------------------------------------------------------------
// affectedNodes
// ---------------------------------------------------------------------------

describe("faults in affectedNodes' iterable", () => {
  it("an endless iterable is refused once it passes maxNodes, not read forever", () => {
    const g = new Graph({ limits: { maxNodes: 1000 } });
    g.addEdge("n1", "n2");
    expect(outcome(() => g.affectedNodes(endless()))).toBe("DG-011");
  });

  it("an iterable that throws, or is not iterable, is refused", () => {
    expect(attack((g) => g.affectedNodes(endless(5)))).toEqual([]);
    for (const bad of WRONG_TYPES) {
      expect(attack((g) => g.affectedNodes(bad as never))).toEqual([]);
    }
  });

  it("non-string members are not names, so they match no node", () => {
    const g = new Graph();
    g.addEdge("a", "b");
    expect([...g.affectedNodes([1, null, {}, "b"] as never)]).toEqual(["a", "b"]);
  });
});

// ---------------------------------------------------------------------------
// Renderers
// ---------------------------------------------------------------------------

describe("faults in render options", () => {
  const RENDERERS = [
    (g: Graph, o: unknown) => toDot(g, o as never),
    (g: Graph, o: unknown) => toMermaid(g, o as never),
    (g: Graph, o: unknown) => toAsciiTable(g, o as never),
  ];

  it("options of any wrong type, and getters that throw, are refused", () => {
    for (const render of RENDERERS) {
      for (const bad of [...WRONG_TYPES, throwingGetter("maxOutputBytes"), throwingGetter("initial")]) {
        expect(attack((g) => render(g, bad))).toEqual([]);
        expect(attack((g) => render(g, { maxOutputBytes: bad }))).toEqual([]);
      }
    }
  });

  it("a graph that is not a graph is refused", () => {
    for (const render of RENDERERS) {
      for (const fake of [...WRONG_TYPES, Object.create(Graph.prototype), { nodes: () => ["x"] }]) {
        expect(outcome(() => render(fake as Graph, undefined)).startsWith("BROKEN")).toBe(false);
      }
    }
  });

  it("nodeAttrs: a throwing Map, throwing attributes and flipping values are handled", () => {
    class SneakyMap extends Map<string, Record<string, string>> {
      override values(): MapIterator<Record<string, string>> {
        throw new Planted("values");
      }
      override get(): Record<string, string> | undefined {
        throw new Planted("get");
      }
    }
    const attacks: unknown[] = [
      new SneakyMap([["a", { label: "x" }]]),
      new Map([["a", throwingGetter("label")]]),
      new Map([["a", throwingProxy({ label: "x" })]]),
      new Map([[throwingProxy({}), { label: "x" }]]),
    ];
    for (const nodeAttrs of attacks) {
      expect(attack((g) => toDot(g, { nodeAttrs: nodeAttrs as never }))).toEqual([]);
    }
  });

  it("an attribute value that flips after it is checked cannot reach the output", () => {
    const f = flipping("safe", { toString: () => '"]; evil [URL="javascript:1' });
    const result = outcome(() =>
      toDot((() => {
        const g = new Graph();
        g.addNode("a");
        return g;
      })(), { nodeAttrs: new Map([["a", f.holder("label") as Record<string, string>]]) }),
    );
    expect(result.startsWith("BROKEN")).toBe(false);
    const g = new Graph();
    g.addNode("a");
    let text = "";
    try {
      text = toDot(g, { nodeAttrs: new Map([["a", flipping("safe", { toString: () => '"]; evil' }).holder("label") as Record<string, string>]]) });
    } catch (error) {
      expect(error instanceof DirectedGraphError).toBe(true);
    }
    expect(text.includes("evil")).toBe(false);
  });

  it("a meter that throws does not break the table", () => {
    const g = new Graph();
    g.addEdge("a", "b");
    expect(outcome(() => toAsciiTable(g, { meter: () => { throw new Planted("m"); } }))).toBe("ok");
  });
});
