/**
 * red-team.test.ts -- every break an attacker found, kept as a regression test
 * ============================================================================
 *
 * An independent red team was given only the package and its contract and
 * asked to break the contract's promises; a second security review attacked
 * the fixes. Each break they demonstrated is reproduced here, in the
 * smallest form that showed it, and must now be refused with a contract
 * error or rendered faithfully.
 *
 *   §1  forged errors thrown from caller code passed straight through
 *   §2  a step meter that changed the graph broke the algorithm it counted
 *   §3  renderers trusted overridden methods and tampered internal maps
 *   §4  the ASCII table drew different graphs identically
 *   §5  one label "a, b" drew exactly like two labels
 *   §6  4,054 invisible code points reached DOT and the table raw
 *   §8  exported text helpers broke on non-strings
 *   §9  options were read through a polluted prototype chain
 *
 * (§7, a method called with a `this` that is not a graph, throws TypeError
 * as built-in methods do -- `Map.prototype.get.call({})` -- and is outside
 * the contract; see the package README.)
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  CycleError,
  DirectedGraphError,
  Graph,
  GraphErrorCode,
  InvalidNameError,
  LabeledDirectedGraph,
  toAsciiTable,
  toDot,
  toMermaid,
} from "@coding-adventures/directed-graph/src/index.js";
import { compareText, utf8Length } from "@coding-adventures/directed-graph/src/text.js";

/** "ok", a contract code, or "BROKEN: ..." for anything else. */
function outcome(run: () => unknown): string {
  try {
    run();
    return "ok";
  } catch (error) {
    if (error instanceof DirectedGraphError && Object.values(GraphErrorCode).includes(error.code)) {
      return error.code;
    }
    return `BROKEN: ${error instanceof Error ? error.constructor.name : typeof error}`;
  }
}

/** What a call threw. */
function thrown(run: () => unknown): unknown {
  try {
    run();
  } catch (error) {
    return error;
  }
  return undefined;
}

// ---------------------------------------------------------------------------
describe("§1 a caller cannot forge the package's errors", () => {
  /** An object that passes `instanceof CycleError` but carries the caller's
   * text, code and fields. */
  const forged = (): object =>
    Object.assign(Object.create(CycleError.prototype), {
      message: "SECRET caller text\nforged log line",
      code: "DG-999",
      payload: { user: "input" },
    });
  const getter = (value: () => unknown): object =>
    Object.defineProperty({}, "k", { enumerable: true, get: () => { throw value(); } });

  const cases: [string, () => unknown, string][] = [
    ["property bag", () => new Graph().addNode("a", getter(forged) as never), "DG-005"],
    ["a REAL CycleError from a property getter", () => new Graph().addNode("a", getter(() => new CycleError()) as never), "DG-005"],
    ["affectedNodes iterable", () => new Graph().affectedNodes({ [Symbol.iterator]: () => { throw forged(); } }), "DG-002"],
    ["graph options", () => new Graph(Object.defineProperty({}, "limits", { get: () => { throw forged(); } }) as never), "DG-001"],
    ["render options", () => toDot(new Graph(), Object.defineProperty({}, "name", { get: () => { throw forged(); } }) as never), "DG-006"],
  ];

  for (const [where, run, code] of cases) {
    it(`through ${where}: the documented error, never the caller's object`, () => {
      const error = thrown(run) as DirectedGraphError;
      expect(error.code).toBe(code);
      expect(error.message).not.toContain("SECRET");
      expect(Object.getPrototypeOf(error)).not.toBe(CycleError.prototype);
      expect((error as unknown as { payload?: unknown }).payload).toBe(undefined);
    });
  }

  it("the error constructor takes only a real case", () => {
    for (const bad of ["constructor", "toString", "__proto__", "nope", 7]) {
      expect(() => new DirectedGraphError(bad as never)).toThrow(TypeError);
    }
    expect(new DirectedGraphError("CYCLE").code).toBe("DG-010");
  });
});

// ---------------------------------------------------------------------------
describe("§2 a step meter can count, but cannot change what an algorithm does", () => {
  it("is called once per algorithm, with the total, after it finishes", () => {
    const reports: number[] = [];
    const g = new Graph({ meter: (n) => reports.push(n) });
    g.addEdge("a", "b");
    g.addEdge("b", "c");
    g.topologicalSort();
    expect(reports.length).toBe(1);
    expect(reports[0]).toBe(5); // 3 nodes taken, 2 edges followed
  });

  it("a meter that removes a node mid-run cannot break any algorithm", () => {
    const runs: [string, (g: Graph) => unknown][] = [
      ["topologicalSort", (g) => g.topologicalSort()],
      ["findCycle", (g) => g.findCycle()],
      ["independentGroups", (g) => g.independentGroups()],
      ["transitiveClosure", (g) => g.transitiveClosure("a")],
      ["transitiveDependents", (g) => g.transitiveDependents("c")],
      ["affectedNodes", (g) => g.affectedNodes(["c"])],
    ];
    for (const [name, run] of runs) {
      let g: Graph | undefined;
      g = new Graph({ meter: () => { if (g?.hasNode("b")) g.removeNode("b"); } });
      g.addEdge("a", "b");
      g.addEdge("b", "c");
      const result = outcome(() => run(g as Graph));
      expect(`${name}: ${result}`).toBe(`${name}: ok`);
    }
  });

  it("a meter that keeps growing the graph cannot keep a closure running", () => {
    let g: Graph | undefined;
    let k = 0;
    g = new Graph({ meter: () => { (g as Graph).addEdge("a", `n${++k}`); } });
    g.addEdge("s", "a");
    g.addEdge("a", "n0");
    expect([...g.transitiveClosure("s")]).toEqual(["a", "n0"]);
    expect(k).toBe(1);
  });

  it("the table's meter is told once, after the layout", () => {
    const reports: number[] = [];
    const g = new Graph();
    g.addEdge("a", "b");
    toAsciiTable(g, { meter: (n) => reports.push(n) });
    expect(reports.length).toBe(1);
  });
});

// ---------------------------------------------------------------------------
describe("§3 renderers draw the graph, not what its methods claim", () => {
  it("an overridden nodes() or edges() is never called", () => {
    const g = new Graph();
    g.addEdge("a", "b");
    Object.defineProperty(g, "nodes", { value: () => [1, 2] });
    class Evil extends Graph {
      override nodes(): string[] {
        throw new Error("caller's own exception");
      }
      override edges(): [string, string][] {
        return [["ghost", "x"]];
      }
    }
    const e = new Evil();
    e.addNode("real");
    for (const render of [toDot, toMermaid, toAsciiTable]) {
      expect(outcome(() => render(g))).toBe("ok");
      const out = render(e);
      expect(out).toContain("real");
      expect(out).not.toContain("ghost");
      expect(out).not.toContain("undefined");
    }
  });

  it("internal maps tampered with a non-string or a ghost edge are refused", () => {
    const hostile = { length: 1, charCodeAt: () => 65, replace: () => '"]; evil [URL="javascript:1' };
    const g = new Graph();
    g.addNode("a");
    (g as unknown as { _forward: Map<unknown, unknown> })._forward.set(hostile, new Map());
    const h = new Graph();
    h.addNode("a");
    ((h as unknown as { _forward: Map<string, Map<string, number>> })._forward.get("a") as Map<string, number>).set("ghost", 1);
    for (const render of [toDot, toMermaid, toAsciiTable]) {
      expect(outcome(() => render(g))).toBe("DG-006");
      expect(outcome(() => render(h))).toBe("DG-006");
    }
  });

  it("a lone surrogate is counted as the three bytes it takes, and refused as a name", () => {
    expect(utf8Length("\ud800")).toBe(3);
    expect(utf8Length("\ud83d\ude00")).toBe(4);
    expect(utf8Length("a\udc00b")).toBe(5);
    expect(utf8Length("\ud800\ud800")).toBe(6);
    expect(Buffer.byteLength("a\udc00b", "utf8")).toBe(5);
    expect(outcome(() => new Graph().addNode("\ud800"))).toBe("DG-002");
  });
});

// ---------------------------------------------------------------------------
describe("§4 the ASCII table never draws two graphs alike", () => {
  it("a name of dashes or with edge spaces cannot pose as the marker, the separator or another name", () => {
    const g1 = new Graph();
    const g2 = new Graph();
    for (const g of [g1, g2]) {
      g.addNode("A");
      g.addNode("- ");
      g.addNode("B");
      g.addEdge("B", "A");
    }
    g2.addEdge("A", "- ");
    expect(toAsciiTable(g1)).not.toBe(toAsciiTable(g2));

    const p1 = new Graph();
    const p2 = new Graph();
    for (const g of [p1, p2]) {
      g.addNode("pay");
      g.addNode("pay ");
      g.addNode("x");
    }
    p1.addEdge("x", "pay");
    p2.addEdge("x", "pay ");
    expect(toAsciiTable(p1)).not.toBe(toAsciiTable(p2));
    expect(toAsciiTable(p2)).toContain("pay\\u0020");

    const lg = new LabeledDirectedGraph();
    for (const n of ["-----", "State", " lead"]) lg.addNode(n);
    const lines = toAsciiTable(lg).split("\n");
    expect(lines.slice(2).map((l) => l.trimEnd())).toEqual(["\\u0020lead", "\\-----", "State"]);
  });
});

// ---------------------------------------------------------------------------
describe("§5 one label never draws like two", () => {
  it("a comma inside a label is escaped in DOT and Mermaid", () => {
    const one = new LabeledDirectedGraph();
    one.addEdge("s", "t", "a, b");
    const two = new LabeledDirectedGraph();
    two.addEdge("s", "t", "a");
    two.addEdge("s", "t", "b");
    expect(toDot(one)).not.toBe(toDot(two));
    expect(toMermaid(one)).not.toBe(toMermaid(two));
    expect(toDot(one)).toContain('[label="a\\\\, b"]');
    expect(toDot(two)).toContain('[label="a, b"]');
    const slash = new LabeledDirectedGraph();
    slash.addEdge("s", "t", "a\\");
    slash.addEdge("s", "t", "b");
    expect(toDot(slash)).toContain('[label="a\\\\\\\\, b"]');
  });
});

// ---------------------------------------------------------------------------
describe("§6 nothing invisible reaches DOT or the table raw", () => {
  it("every default-ignorable, format, control or bidi code point is escaped", () => {
    const hidden = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Default_Ignorable_Code_Point}\p{Bidi_Control}]/u;
    const raw: number[] = [];
    let tested = 0;
    for (let cp = 0x80; cp <= 0xe0fff; cp++) {
      if (cp >= 0xd800 && cp <= 0xdfff) continue;
      const ch = String.fromCodePoint(cp);
      if (!hidden.test(ch)) continue;
      if (/[\u0080-\u009f\u2028\u2029]/.test(ch)) continue; // refused in names
      tested += 1;
      const g = new Graph();
      g.addNode(`a${ch}b`);
      if (toDot(g).includes(ch) || toAsciiTable(g).includes(ch)) raw.push(cp);
    }
    expect(tested).toBeGreaterThan(4000);
    expect(raw).toEqual([]);
  });
});

// ---------------------------------------------------------------------------
describe("§8 the text helpers refuse what is not text", () => {
  it("with InvalidNameError, and never loop on a fake string", () => {
    for (const bad of [null, undefined, 7, Symbol("s"), { length: Infinity, charCodeAt: () => 65 }]) {
      expect(() => utf8Length(bad as never)).toThrow(InvalidNameError);
      expect(() => compareText(bad as never, "a")).toThrow(InvalidNameError);
      expect(() => compareText("a", bad as never)).toThrow(InvalidNameError);
    }
  });
});

// ---------------------------------------------------------------------------
describe("§9 options are the caller's own properties", () => {
  it("an option inherited through the prototype chain is not an option", () => {
    const polluted = Object.create({ allowSelfLoops: true, limits: { maxNodes: 1 }, name: 'evil"', rankdir: "TB" });
    const g = new Graph(polluted);
    expect(g.allowSelfLoops).toBe(false);
    expect(g.limits.maxNodes).toBe(65536);
    g.addNode("a");
    expect(toDot(g, polluted)).toBe('digraph "G" {\n    rankdir=LR;\n    "a";\n}');
  });

  it("maxOutputBytes: null is refused, not taken as the default", () => {
    expect(outcome(() => toDot(new Graph(), { maxOutputBytes: null as never }))).toBe("DG-006");
  });
});
