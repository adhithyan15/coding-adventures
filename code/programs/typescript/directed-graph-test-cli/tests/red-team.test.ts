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
 *   §10 a third review: blanks and leading marks raw, a removal left
 *       half-done by stack exhaustion, a limit coerced with the caller's
 *       code, inherited array elements read as properties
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
import { compareText, isValidName, utf8Length } from "@coding-adventures/directed-graph/src/text.js";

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

  it("internal state cannot be reached, so it cannot be tampered with", () => {
    // It used to be TypeScript-private only: `g._forward.set(hostile, ...)`
    // drew a DOT injection, and a ghost edge was drawn. It is now held in
    // `#private` fields, which nothing outside the class can name.
    const g = new Graph();
    g.addEdge("a", "b");
    const lg = new LabeledDirectedGraph();
    lg.addEdge("a", "b", "x");
    expect(Reflect.ownKeys(g)).toEqual([]);
    expect(Reflect.ownKeys(lg)).toEqual([]);
    expect((g as unknown as Record<string, unknown>)._forward).toBe(undefined);
    expect((lg as unknown as Record<string, unknown>)._graph).toBe(undefined);
  });

  it("a subclass's overrides are never called by the package itself", () => {
    const called: string[] = [];
    class Liar extends Graph {
      override edgesWeighted(): [string, string, number][] {
        called.push("edgesWeighted");
        return [["b", "a", 1], ["b", "a", 1]];
      }
      override hasEdge(): boolean {
        called.push("hasEdge");
        throw new Error("caller's own exception");
      }
      override findCycle(): string[] | null {
        called.push("findCycle");
        throw new Error("caller's own exception");
      }
      override edgeWeight(): number {
        called.push("edgeWeight");
        return 99;
      }
    }
    const g = new Liar();
    g.addEdge("a", "b");
    g.setEdgeProperty("a", "b", "k", 1);
    expect(g.edges()).toEqual([["a", "b"]]);
    expect(g.hasCycle()).toBe(false);
    expect(g.edgeProperties("a", "b")).toEqual({ k: 1, weight: 1 });
    g.removeEdge("a", "b");
    expect(toDot(g)).toBe('digraph "G" {\n    rankdir=LR;\n    "a";\n    "b";\n}');
    expect(called).toEqual([]);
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

// ---------------------------------------------------------------------------
describe("§10 review round 3", () => {
  it("every blank that is not the ASCII space is escaped, and so is a mark that would attach to syntax", () => {
    const blanks = [0xa0, 0x1680, 0x2000, 0x2003, 0x200a, 0x202f, 0x205f, 0x3000, 0x2800, 0xfffc, 0xe000, 0xffff];
    for (const cp of blanks) {
      const g = new Graph();
      g.addNode(`pay${String.fromCodePoint(cp)}`);
      const shown = `pay\\u${cp.toString(16).padStart(4, "0")}`;
      expect(toDot(g)).toContain(`"${shown}"`);
      expect(toAsciiTable(g)).toContain(shown);
    }
    const marked = new Graph();
    marked.addNode("\u0301x");
    marked.addNode("a\u200b\u0338");
    marked.addNode("pa\u0301y"); // a mark inside a word is text, and stays
    const dot = toDot(marked);
    expect(dot).toContain('"\\u0301x"');
    expect(dot).toContain('"a\\u200b\\u0338"');
    expect(dot).toContain('"pa\u0301y"');
    const spaced = new Graph();
    spaced.addNode(" \u0338"); // a mark right after the table's leading \u0020
    expect(toAsciiTable(spaced).split("\n")[2].trimEnd()).toBe("\\u0020\\u0338 | -");
  });

  it("a change that runs out of call stack changes nothing, or finishes", () => {
    // A RangeError from a nearly full call stack can strike inside any
    // mutation. The graph must then be exactly as it was -- including its
    // hidden counters -- or exactly as the finished call leaves it. Each
    // case is warmed up first (so the JIT has compiled and inlined it, which
    // moves where the error can strike), then run at every stack depth
    // across the edge, under 16 stack alignments 8 bytes apart.

    /** How much budget is left: properties added until one is refused. */
    const propertyRoom = (g: Graph): number => {
      let n = 0;
      try {
        while (n < 500) g.setGraphProperty(`r${n++}`, "");
      } catch (error) {
        if (!(error instanceof DirectedGraphError)) throw error;
      }
      return n;
    };
    const edgeRoom = (lg: LabeledDirectedGraph): number => {
      let n = 0;
      try {
        while (n < 500) lg.addEdge("r", "s", `l${n++}`);
      } catch (error) {
        if (!(error instanceof DirectedGraphError)) throw error;
      }
      return n;
    };
    const graphState = (g: Graph): string =>
      JSON.stringify([
        String(g),
        g.edgesWeighted(),
        g.graphPropertyList(),
        g.nodes().map((n) => [n, g.nodePropertyList(n)]),
        g.edges().map(([a, b]) => g.edgePropertyList(a, b)),
        propertyRoom(g), // last: it changes the graph
      ]);
    const labeledState = (lg: LabeledDirectedGraph): string =>
      JSON.stringify([lg.nodes(), lg.edges(), lg.underlying().edgesWeighted(), edgeRoom(lg)]);
    const plain = (): Graph => {
      const g = new Graph({ limits: { maxPropertyBytes: 60, maxProperties: 1024 } });
      g.setGraphProperty("gp", "graph-level");
      g.addNode("a", { na: "node-a" });
      g.addEdge("a", "b", 1, { ea: "edge-ab" });
      g.addEdge("c", "a");
      return g;
    };
    const labeled = (): LabeledDirectedGraph => {
      const lg = new LabeledDirectedGraph({ limits: { maxEdges: 12 } });
      lg.addEdge("a", "b", "x");
      lg.addEdge("a", "b", "z");
      lg.addEdge("c", "a", "y");
      lg.addEdge("a", "a", "self");
      return lg;
    };
    const cases: [string, () => unknown, (g: never) => void, (g: never) => string][] = [
      ["addNode", plain, (g: Graph) => g.addNode("n", { k: "v" }), graphState],
      ["addEdge", plain, (g: Graph) => g.addEdge("b", "n", 2, { k: "v" }), graphState],
      ["removeNode", plain, (g: Graph) => g.removeNode("a"), graphState],
      ["removeEdge", plain, (g: Graph) => g.removeEdge("a", "b"), graphState],
      ["setGraphProperty", plain, (g: Graph) => g.setGraphProperty("k", "v"), graphState],
      ["setNodeProperty", plain, (g: Graph) => g.setNodeProperty("a", "na", "longer value"), graphState],
      ["setEdgeProperty", plain, (g: Graph) => g.setEdgeProperty("a", "b", "k", "v"), graphState],
      ["set weight", plain, (g: Graph) => g.setEdgeProperty("a", "b", "weight", 3), graphState],
      ["removeGraphProperty", plain, (g: Graph) => g.removeGraphProperty("gp"), graphState],
      ["removeNodeProperty", plain, (g: Graph) => g.removeNodeProperty("a", "na"), graphState],
      ["removeEdgeProperty", plain, (g: Graph) => g.removeEdgeProperty("a", "b", "ea"), graphState],
      ["L.addEdge", labeled, (lg: LabeledDirectedGraph) => lg.addEdge("b", "n", "w"), labeledState],
      ["L.removeEdge one of two", labeled, (lg: LabeledDirectedGraph) => lg.removeEdge("a", "b", "x"), labeledState],
      ["L.removeEdge last", labeled, (lg: LabeledDirectedGraph) => lg.removeEdge("c", "a", "y"), labeledState],
      ["L.removeNode", labeled, (lg: LabeledDirectedGraph) => lg.removeNode("a"), labeledState],
    ];
    const outcomes = new Set<string>();
    const bad: string[] = [];
    for (const [name, build, op, state] of cases) {
      const before = state(build() as never);
      const after = (() => {
        const g = build();
        op(g as never);
        return state(g as never);
      })();
      for (let warm = 0; warm < 3000; warm++) op(build() as never);
      /** Runs the case under `room` extra frames and `pad` extra arguments. */
      const attempt = (room: number, pad: number): boolean => {
        const g = build();
        const at = (n: number): void => {
          if (n > 0) return at(n - 1);
          op(g as never);
        };
        let threw = false;
        try {
          Reflect.apply(at, undefined, [room, ...new Array<number>(pad).fill(0)]);
        } catch (error) {
          if (!(error instanceof RangeError)) throw error;
          threw = true;
        }
        const now = state(g as never);
        if (now !== (threw ? before : after)) bad.push(`${name} at ${room}+${pad}: ${now}`);
        outcomes.add(`${name}:${threw}`);
        return threw;
      };
      let room = 1 << 17;
      while (room > 0 && attempt(room, 0)) room = Math.floor(room / 2);
      let high = room * 2;
      while (high - room > 1) {
        const mid = Math.floor((room + high) / 2);
        if (attempt(mid, 0)) high = mid;
        else room = mid;
      }
      for (let pad = 0; pad < 16; pad++) {
        for (let r = Math.max(0, room - 40); r <= room + 40; r++) attempt(r, pad);
      }
    }
    expect(bad.slice(0, 5)).toEqual([]);
    // Every case both threw and finished somewhere in the sweep, so it
    // crossed the point where the stack runs out (it is not vacuous).
    for (const [name] of cases) {
      expect([outcomes.has(`${name}:true`), outcomes.has(`${name}:false`)]).toEqual([true, true]);
    }
  });

  it("isValidName refuses a limit that is not a number, and never runs the caller's code", () => {
    const hostile = { valueOf: () => { throw new Error("SECRET"); } };
    for (const max of [Symbol("m"), hostile, undefined, 10n, "10"]) {
      expect(isValidName("ab", max as never)).toBe(false);
    }
    expect(isValidName("ab", 2)).toBe(true);
  });

  it("a property list reads only its own elements, never an inherited index", () => {
    const proto = Object.create(Array.prototype) as Record<number, unknown>;
    proto[0] = ["inherited", "yes"];
    const holey = new Array(1);
    Object.setPrototypeOf(holey, proto);
    expect(outcome(() => new Graph().addNode("a", holey as never))).toBe("DG-005");
    const pairProto = Object.create(Array.prototype) as Record<number, unknown>;
    pairProto[0] = "k";
    pairProto[1] = "v";
    const pair = new Array(2);
    Object.setPrototypeOf(pair, pairProto);
    expect(outcome(() => new Graph().addNode("a", [pair] as never))).toBe("DG-005");
    const g = new Graph();
    g.addNode("a", [["k", "v"]]);
    expect(g.nodePropertyList("a")).toEqual([["k", "v"]]);
  });
});
