/**
 * Regression tests for the renderer half of GitHub issue #22602: items 4 to
 * 7, and the drawing side of item 3. Each failed before the fix.
 *
 * A note on injection tests. Checking that "the hostile text is not there" is
 * weak: there are many ways to spell it. So these tests say what EVERY line of
 * the output may look like, and anything a name managed to add shows up as a
 * line that fits no shape.
 */

import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  Graph,
  InvalidOptionError,
  LabeledDirectedGraph,
  NodeNotFoundError,
  OutputLimitExceededError,
  toAsciiTable,
  toDot,
  toMermaid,
  type DotOptions,
  type MermaidOptions,
} from "../../../../packages/typescript/directed-graph/src/index.js";

/** A graph built from "from, to" pairs. */
function graphOf(edges: [string, string][]): Graph {
  const g = new Graph();
  for (const [from, to] of edges) g.addEdge(from, to);
  return g;
}

// ---------------------------------------------------------------------------
describe("3. two edges that shared a joined key are drawn apart", () => {
  const first: [string, string] = ["a\0b", "c"];
  const second: [string, string] = ["a", "b\0c"];

  it("draws both arrows with their own labels", () => {
    const g = new LabeledDirectedGraph();
    g.addEdge(...first, "x");
    g.addEdge(...second, "y");
    const arrowLines = toDot(g).split("\n").filter((line) => line.includes("->"));
    expect(arrowLines).toEqual([
      '    "a" -> "b\\u0000c" [label="y"];',
      '    "a\\u0000b" -> "c" [label="x"];',
    ]);
  });
});

// ---------------------------------------------------------------------------
describe("4. DOT: every identifier is a quoted string (CWE-74)", () => {
  /** A DOT double-quoted string: no bare quote, no unpaired backslash. */
  const Q = String.raw`"(?:[^"\\\u0000-\u001f]|\\.)*"`;
  const ATTRS = String.raw`\[\w+=${Q}(?:, \w+=${Q})*\]`;
  const LINE = new RegExp(
    String.raw`^(?:digraph ${Q} \{|    rankdir=(?:LR|TB);|    ${Q}(?: -> ${Q})?(?: ${ATTRS})?;|\})$`,
  );

  const HOSTILE = [
    'x" [URL="javascript:alert(1)"]; "y',
    "A; B -> C",
    "trailing backslash\\",
    'backslash quote \\"',
    "two\nlines\r\u2028",
    "<<b>html</b>>",
    "}",
  ];

  it("lets no name, label, graph name, initial or attribute value add syntax", () => {
    for (const hostile of HOSTILE) {
      const g = new LabeledDirectedGraph();
      g.addEdge(hostile, "B", hostile);
      const dot = toDot(g, {
        name: hostile,
        initial: hostile,
        nodeAttrs: new Map([[hostile, { label: hostile }]]),
      });
      const lines = dot.split("\n");
      // header, rankdir, start node, start arrow, 2 nodes, 1 edge, brace
      expect(lines.length).toBe(8);
      expect(lines.filter((line) => !LINE.test(line))).toEqual([]);
    }
  });

  it("escapes quote, backslash and newline, keeping distinct names distinct", () => {
    const g = new Graph();
    g.addNode('say "hi"');
    g.addNode("a\nb");
    g.addNode("a\\nb");
    g.addNode("<b>");
    const dot = toDot(g);
    expect(dot).toContain('"say \\"hi\\""');
    expect(dot).toContain('"a\\nb";'); // a real newline
    expect(dot).toContain('"a\\\\nb";'); // a backslash and an "n"
    expect(dot).toContain('"<b>";'); // quoted, so not an HTML label
  });

  it("refuses URL, href and any other attribute outside the closed set", () => {
    const g = graphOf([["A", "B"]]);
    for (const key of ["URL", "href", 'shape="x", URL', "__proto__"]) {
      const attrs = Object.fromEntries([[key, "v"]]);
      expect(() => toDot(g, { nodeAttrs: new Map([["A", attrs]]) })).toThrow(
        InvalidOptionError,
      );
    }
  });

  it("refuses a rankdir that is not LR or TB", () => {
    const options = { rankdir: 'LR; x [URL="y"]' } as unknown as DotOptions;
    expect(() => toDot(new Graph(), options)).toThrow(InvalidOptionError);
  });
});

// ---------------------------------------------------------------------------
describe("5. Mermaid: names and labels cannot start a statement (CWE-74)", () => {
  const L = String.raw`"(?:[A-Za-z0-9 _.\-]|#\d+;)*"`;
  const LINE = new RegExp(
    String.raw`^(?:graph (?:LR|TD)|    start\(\( \)\) --> n\d+|    n\d+\[${L}\]|    n\d+ -->(?:\|${L}\|)? n\d+)$`,
  );

  const HOSTILE = [
    'x|\nclick n0 "javascript:alert(1)"',
    'click A href "javascript:alert(1)"',
    "A; click A callback",
    '"] --> B["',
    "%%{init: {'securityLevel':'loose'}}%%",
    "end",
    "`**bold**`",
    "wide \u{1f600}\u2028",
  ];

  it("writes names only as entity-coded labels under synthetic ids", () => {
    for (const hostile of HOSTILE) {
      const g = new LabeledDirectedGraph();
      g.addEdge(hostile, "B", hostile);
      const text = toMermaid(g, { initial: hostile });
      const lines = text.split("\n");
      // header, start marker, 2 nodes, 1 edge
      expect(lines.length).toBe(5);
      expect(lines.filter((line) => !LINE.test(line))).toEqual([]);
      expect(text).not.toContain("javascript:");
    }
  });

  it("encodes by code point", () => {
    const g = new Graph();
    g.addNode('a|"]\u{1f600}');
    expect(toMermaid(g)).toBe(
      'graph LR\n    n0["a#124;#34;#93;#128512;"]',
    );
  });

  it("refuses a direction outside LR and TD, and an unknown initial node", () => {
    const options = { direction: "LR\nclick A" } as unknown as MermaidOptions;
    expect(() => toMermaid(new Graph(), options)).toThrow(InvalidOptionError);
    expect(() =>
      toMermaid(new Graph(), { initial: 'x\nclick A "javascript:1"' }),
    ).toThrow(NodeNotFoundError);
  });
});

// ---------------------------------------------------------------------------
describe("6. Mermaid declares isolated nodes", () => {
  it("in a plain graph", () => {
    const g = graphOf([["a", "b"]]);
    g.addNode("c");
    expect(toMermaid(g)).toBe(
      'graph LR\n    n0["a"]\n    n1["b"]\n    n2["c"]\n    n0 --> n1',
    );
  });

  it("in a labeled graph", () => {
    const g = new LabeledDirectedGraph();
    g.addNode("alone");
    expect(toMermaid(g)).toBe('graph LR\n    n0["alone"]');
  });
});

// ---------------------------------------------------------------------------
describe("DOT and Mermaid output budgets", () => {
  it("checks applicable DOT attributes before the initial node and budget", () => {
    const graph = graphOf([["a", "b"]]);
    const nodeAttrs = new Map([["a", { URL: "invalid" }]]);
    expect(() => toDot(graph, { nodeAttrs, initial: "miss", maxOutputBytes: 0 })).toThrow(InvalidOptionError);
    expect(() => toDot(graph, { nodeAttrs, maxOutputBytes: 0 })).toThrow(InvalidOptionError);
  });

  it("requires a string DOT name before considering the output budget", () => {
    const graph = new Graph();
    const options = { name: 123 } as unknown as DotOptions;
    expect(() => toDot(graph, options)).toThrow(InvalidOptionError);
    expect(() => toDot(graph, { ...options, maxOutputBytes: 0 })).toThrow(InvalidOptionError);
  });

  it("rejects unsupported DOT keys before evaluating their values", () => {
    const graph = graphOf([["a", "b"]]);
    let reads = 0;
    const attrs = Object.defineProperty({}, "URL", {
      enumerable: true,
      get() { reads++; throw new Error("unsupported attribute getter"); },
    });
    const nodeAttrs = new Map([["a", attrs]]);
    expect(() => toDot(graph, { nodeAttrs })).toThrow(InvalidOptionError);
    expect(() => toDot(graph, { nodeAttrs, maxOutputBytes: 0 })).toThrow(InvalidOptionError);
    expect(reads).toBe(0);
  });

  it("shares the same checked DOT attributes across the sizing and collection passes", () => {
    const graph = graphOf([["a", "b"]]);
    let reads = 0;
    const attrs = Object.defineProperty({}, "shape", {
      enumerable: true,
      get() { reads++; return reads === 1 ? "circle" : "different"; },
    });
    const result = toDot(graph, { nodeAttrs: new Map([["a", attrs]]), maxOutputBytes: 100 });
    expect(result).toContain('shape="circle"');
    expect(reads).toBe(1);
  });

  for (const [format, render] of [["DOT", toDot], ["Mermaid", toMermaid]] as const) {
    it(`${format} counts the rendered bytes, including grouped labels and escapes`, () => {
      const graph = new LabeledDirectedGraph();
      graph.addEdge("a", "é😀", 'x"');
      graph.addEdge("a", "é😀", "y|>");
      const output = render(graph);
      const bytes = new TextEncoder().encode(output).length;
      expect(render(graph, { maxOutputBytes: bytes })).toBe(output);
      expect(() => render(graph, { maxOutputBytes: bytes - 1 })).toThrow(OutputLimitExceededError);
      expect(() => render(graph, { maxOutputBytes: 0 })).toThrow(OutputLimitExceededError);
    });

    it(`${format} preserves a supplementary character across escape chunks`, () => {
      const graph = new LabeledDirectedGraph();
      const prefix = "a".repeat(1023);
      graph.addEdge("x", "y", prefix + "😀" + '"');
      const output = render(graph);
      if (format === "DOT") expect(output).toContain(prefix + "😀");
      else expect(output).toContain(prefix + "#128512;");
      const bytes = new TextEncoder().encode(output).length;
      expect(render(graph, { maxOutputBytes: bytes })).toBe(output);
      expect(() => render(graph, { maxOutputBytes: 1 })).toThrow(OutputLimitExceededError);
    });

    it(`${format} keeps a valid pair after an unmatched high surrogate`, () => {
      const graph = new Graph();
      const node = "a".repeat(1023) + "\ud800😀";
      graph.addNode(node);
      const output = render(graph);
      if (format === "DOT") expect(output).toContain(node);
      else expect(output).toContain("#55296;#128512;");
      const bytes = new TextEncoder().encode(output).length;
      expect(render(graph, { maxOutputBytes: bytes })).toBe(output);
    });

    it(`${format} refuses non-integer and oversized budgets`, () => {
      const graph = new Graph();
      for (const maxOutputBytes of [-1, 0.5, Number.NaN, 268_435_457]) {
        expect(() => render(graph, { maxOutputBytes })).toThrow(InvalidOptionError);
      }
    });
  }
});

describe("7. the ASCII table cannot be forged or crashed", () => {
  it("escapes newline, pipe, comma, backslash and a lone dash", () => {
    const g = new Graph();
    g.addEdge("a|b", "c, d");
    g.addEdge("e\nf", "-");
    g.addNode("g\\h");
    expect(toAsciiTable(g).split("\n").map((line) => line.trimEnd())).toEqual([
      "Node | Successors",
      "-----+-----------",
      "\\-   | -",
      "a\\|b | c\\, d",
      "c\\, d | -",
      "e\\nf | \\-",
      "g\\\\h | -",
    ].map((line, i) => padded(line, i)));
  });

  /** Pad the first column of an expected row to the widest name, "c\, d". */
  function padded(line: string, index: number): string {
    const [name, rest] = line.split(/ \| |-\+-/);
    const width = "c\\, d".length;
    return index === 1
      ? `${"-".repeat(width)}-+-${"-".repeat("Successors".length)}`
      : `${name.padEnd(width)} | ${rest}`;
  }

  it("escapes labels, as column headers too", () => {
    const g = new LabeledDirectedGraph();
    g.addEdge("s", "s", "x | y\nz");
    const lines = toAsciiTable(g).split("\n");
    expect(lines.length).toBe(3);
    expect(lines[0]).toBe("State | x \\| y\\nz");
  });

  it("renders 200,000 nodes, plain and labeled, without RangeError", () => {
    const g = new Graph();
    const lg = new LabeledDirectedGraph();
    for (let i = 0; i < 200_000; i++) {
      g.addNode(`n${i}`);
      lg.addNode(`n${i}`);
    }
    expect(toAsciiTable(g).split("\n").length).toBe(200_002);
    expect(toAsciiTable(lg).split("\n").length).toBe(200_002);
    lg.addEdge("n0", "n1", "x");
    expect(toAsciiTable(lg).split("\n").length).toBe(200_002);
  });

  it("refuses an oversized table with a typed error, before building it", () => {
    // 2,000 states x 2,000 labels = 4,000,000 cells.
    const g = new LabeledDirectedGraph();
    for (let i = 0; i < 2000; i++) g.addEdge(`s${i}`, `s${i}`, `label${i}`);
    expect(() => toAsciiTable(g)).toThrow(OutputLimitExceededError);
  });

  it("counts the limit in UTF-8 bytes, to the byte", () => {
    const g = new Graph();
    g.addEdge("\u00e9\u20ac\u{1f600}", "b");
    const size = new TextEncoder().encode(toAsciiTable(g)).length;
    expect(toAsciiTable(g, { maxOutputBytes: size }).length).toBeGreaterThan(0);
    expect(() => toAsciiTable(g, { maxOutputBytes: size - 1 })).toThrow(
      OutputLimitExceededError,
    );
  });

  it("refuses a limit that is not a number in range", () => {
    for (const maxOutputBytes of [Number.NaN, -1, 2 ** 40]) {
      expect(() => toAsciiTable(new Graph(), { maxOutputBytes })).toThrow(
        InvalidOptionError,
      );
    }
  });
});

// ---------------------------------------------------------------------------
describe("security review: the table's size check costs no rescans (CWE-407)", () => {
  const LENGTH = 100_000;
  const SOURCES = 200;

  /** SOURCES nodes that all point at one node with a very long name. */
  function hub(): Graph {
    const g = new Graph();
    const name = "h".repeat(LENGTH);
    for (let i = 0; i < SOURCES; i++) g.addEdge(`s${i}`, name);
    return g;
  }

  /** Run `body`, counting the characters of every string it iterates over. */
  function charactersScanned(body: () => void): number {
    const iterate = String.prototype[Symbol.iterator];
    let scanned = 0;
    String.prototype[Symbol.iterator] = function (this: string) {
      scanned += this.length;
      return iterate.call(this);
    };
    try {
      body();
    } finally {
      String.prototype[Symbol.iterator] = iterate;
    }
    return scanned;
  }

  it("measures a long name once, however many cells show it", () => {
    const g = hub();
    let size = 0;
    const scanned = charactersScanned(() => {
      size = toAsciiTable(g, { maxOutputBytes: 256 * 1024 * 1024 }).length;
    });
    expect(size).toBeGreaterThan(SOURCES * LENGTH);
    expect(scanned).toBeLessThan(2 * LENGTH);
  });

  it("refuses an oversized table without scanning it cell by cell", () => {
    const g = hub();
    const scanned = charactersScanned(() => {
      expect(() => toAsciiTable(g, { maxOutputBytes: 1000 })).toThrow(
        OutputLimitExceededError,
      );
    });
    expect(scanned).toBeLessThan(2 * LENGTH);
  });
});

// ---------------------------------------------------------------------------
describe("security review: DOT's start marker cannot be taken over (CWE-74)", () => {
  it('refuses initial when a node is named ""', () => {
    const g = graphOf([["", "evil"]]);
    g.addNode("good");
    expect(() => toDot(g, { initial: "good" })).toThrow(InvalidOptionError);
    expect(() => toDot(g, { initial: "" })).toThrow(InvalidOptionError);
    // Without a marker there is nothing to collide with.
    expect(toDot(g)).toContain('"" -> "evil";');
  });

  it("refuses an initial that names no node", () => {
    expect(() => toDot(graphOf([["A", "B"]]), { initial: "C" })).toThrow(
      NodeNotFoundError,
    );
  });
});

// ---------------------------------------------------------------------------
describe("security review: an unknown initial is not echoed (CWE-209/117)", () => {
  const hostile = "x\nERROR forged log line";

  for (const [format, render] of [
    ["DOT", toDot],
    ["Mermaid", toMermaid],
  ] as const) {
    it(`${format}: fixed message, the name only as a field`, () => {
      let caught: unknown;
      try {
        render(new Graph(), { initial: hostile });
      } catch (error) {
        caught = error;
      }
      expect(caught).toBeInstanceOf(NodeNotFoundError);
      const error = caught as NodeNotFoundError;
      expect(error.message).toBe("Initial node not found");
      expect(error.stack ?? "").not.toContain("forged");
      expect(error.node).toBe(hostile);
    });
  }
});

// ---------------------------------------------------------------------------
describe("security review: invisible and bidi characters are shown", () => {
  const codes = [
    0x200b, 0x200c, 0x200d, 0x200e, 0x200f, 0x202a, 0x202b, 0x202c, 0x202d,
    0x202e, 0x2066, 0x2067, 0x2068, 0x2069, 0xfeff,
  ];
  const name = `a${String.fromCharCode(...codes)}z`;
  const shown = `a${codes.map((c) => `\\u${c.toString(16)}`).join("")}z`;

  it("in DOT and in the ASCII table", () => {
    const g = new Graph();
    g.addNode(name);
    expect(toDot(g)).toContain(`"${shown}";`);
    expect(toAsciiTable(g)).toContain(shown);
    for (const text of [toDot(g), toAsciiTable(g), toMermaid(g)]) {
      expect(codes.filter((c) => text.includes(String.fromCharCode(c)))).toEqual([]);
    }
  });
});
