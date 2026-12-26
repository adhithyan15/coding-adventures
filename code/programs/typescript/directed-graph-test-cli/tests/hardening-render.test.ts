/**
 * Regression tests for the renderer half of GitHub issue #22602: items 4 to
 * 7, and the drawing side of item 3. Each failed before the fix.
 *
 * A note on injection tests. Checking that "the hostile text is not there" is
 * weak: there are many ways to spell it. So these tests say what EVERY line of
 * the output may look like, and anything a name managed to add shows up as a
 * line that fits no shape.
 */

import { inspect } from "node:util";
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
  isValidName,
  InvalidLabelError,
  InvalidNameError,
  type DotOptions,
  type MermaidOptions,
} from "@coding-adventures/directed-graph/src/index.js";

/** A graph built from "from, to" pairs. */
function graphOf(edges: [string, string][]): Graph {
  const g = new Graph();
  for (const [from, to] of edges) g.addEdge(from, to);
  return g;
}

// ---------------------------------------------------------------------------
describe("3. two edges that shared a joined key are drawn apart", () => {
  // Joined with "/", both pairs read "a/b/c" (NUL is no longer a valid name).
  const first: [string, string] = ["a/b", "c"];
  const second: [string, string] = ["a", "b/c"];

  it("draws both arrows with their own labels", () => {
    const g = new LabeledDirectedGraph();
    g.addEdge(...first, "x");
    g.addEdge(...second, "y");
    const arrowLines = toDot(g).split("\n").filter((line) => line.includes("->"));
    expect(arrowLines).toEqual([
      '    "a" -> "b/c" [label="y"];',
      '    "a/b" -> "c" [label="x"];',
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
      // A control character makes a NAME invalid (contract S2), so such text
      // is refused as a node or label and is tried where free text is still
      // allowed: the graph name and attribute values.
      const asName = isValidName(hostile, 1024);
      const node = asName ? hostile : "A";
      const g = new LabeledDirectedGraph();
      if (!asName) expect(() => g.addEdge(hostile, "B", "x")).toThrow(InvalidNameError);
      g.addEdge(node, "B", asName ? hostile : "x");
      const dot = toDot(g, {
        name: hostile,
        initial: node,
        nodeAttrs: new Map([[node, { label: hostile }]]),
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
    g.addNode("a\\nb");
    g.addNode("<b>");
    // A newline can no longer be in a name; it can be in the graph's name.
    const dot = toDot(g, { name: "a\nb" });
    expect(dot).toContain('"say \\"hi\\""');
    expect(dot).toContain('digraph "a\\nb" {'); // a real newline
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
      if (!isValidName(hostile, 1024)) {
        // Refused at the door (contract S2): it can never reach a diagram.
        expect(() => g.addEdge(hostile, "B", "x")).toThrow(InvalidNameError);
        continue;
      }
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
describe("7. the ASCII table cannot be forged or crashed", () => {
  it("escapes newline, pipe, comma, backslash and a lone dash", () => {
    const g = new Graph();
    g.addEdge("a|b", "c, d");
    g.addEdge("e\\nf", "-");
    g.addNode("g\\h");
    expect(() => g.addNode("e\nf")).toThrow(InvalidNameError);
    expect(toAsciiTable(g).split("\n").map((line) => line.trimEnd())).toEqual([
      "Node | Successors",
      "-----+-----------",
      "\\-   | -",
      "a\\|b | c\\, d",
      "c\\, d | -",
      "e\\\\nf | \\-",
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
    g.addEdge("s", "s", "x | y,z\u202e");
    expect(() => g.addEdge("s", "s", "y\nz")).toThrow(InvalidLabelError);
    const lines = toAsciiTable(g).split("\n");
    expect(lines.length).toBe(3);
    expect(lines[0]).toBe("State | x \\| y\\,z\\u202e");
  });

  it("renders 200,000 nodes, plain and labeled, without RangeError", () => {
    const limits = { maxNodes: 200_000 };
    const g = new Graph({ limits });
    const lg = new LabeledDirectedGraph({ limits });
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
  // The longest name allowed (the hard maximum), pointed at by many nodes.
  const LENGTH = 4096;
  const SOURCES = 500;

  /** SOURCES nodes that all point at one node with a very long name. */
  function hub(): Graph {
    const g = new Graph({ limits: { maxNameBytes: LENGTH } });
    const name = "h".repeat(LENGTH);
    for (let i = 0; i < SOURCES; i++) g.addEdge(`s${i}`, name);
    return g;
  }

  /** Characters the table measured while sizing itself, counted by the
   * injected meter (no patching; CI-S16). */
  function measured(g: Graph, maxOutputBytes: number): { chars: number; error: unknown } {
    let chars = 0;
    let error: unknown;
    try {
      toAsciiTable(g, { maxOutputBytes, meter: (n) => { chars += n; } });
    } catch (e) {
      error = e;
    }
    return { chars, error };
  }

  it("measures a long name once, however many cells show it", () => {
    const { chars, error } = measured(hub(), 256 * 1024 * 1024);
    expect(error).toBe(undefined);
    // One measurement of the long name plus the short ones; measuring it in
    // every cell would be SOURCES x LENGTH = 2,048,000.
    expect(chars).toBeLessThan(2 * LENGTH);
  });

  it("refuses an oversized table without scanning it cell by cell", () => {
    const { chars, error } = measured(hub(), 1000);
    expect(error instanceof OutputLimitExceededError).toBe(true);
    expect(chars).toBeLessThan(2 * LENGTH);
  });

  it("the meter is not vacuous: a table of distinct names measures them all", () => {
    const g = new Graph();
    for (let i = 0; i < 100; i++) g.addEdge(`s${i}`, `t${i}`);
    expect(measured(g, 1 << 20).chars).toBeGreaterThan(200);
  });
});

// ---------------------------------------------------------------------------
describe("security review: DOT's start marker cannot be taken over (CWE-74)", () => {
  it('no node can be named "", the start marker (contract S2)', () => {
    expect(() => graphOf([["", "evil"]])).toThrow(InvalidNameError);
    expect(() => new LabeledDirectedGraph().addNode("")).toThrow(InvalidNameError);
    const g = graphOf([["good", "evil"]]);
    expect(toDot(g, { initial: "good" })).toContain('    "" -> "good";');
    expect(() => toDot(g, { initial: "" })).toThrow(NodeNotFoundError);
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
    it(`${format}: fixed message, and the name nowhere in the error (contract S4)`, () => {
      let caught: unknown;
      try {
        render(new Graph(), { initial: hostile });
      } catch (error) {
        caught = error;
      }
      expect(caught).toBeInstanceOf(NodeNotFoundError);
      const error = caught as NodeNotFoundError;
      expect(error.code).toBe("DG-008");
      expect(error.message).not.toContain("forged");
      expect(error.stack ?? "").not.toContain("forged");
      expect(inspect(error, { showHidden: true, depth: 5 })).not.toContain("forged");
      expect(error.cause).toBe(undefined);
    });
  }
});

// ---------------------------------------------------------------------------
describe("security review: invisible and bidi characters are shown", () => {
  const codes = [
    0x200b, 0x200c, 0x200d, 0x200e, 0x200f, 0x202a, 0x202b, 0x202c, 0x202d,
    0x202e, 0x2066, 0x2067, 0x2068, 0x2069, 0xfeff,
    // Found in a later review: the Arabic letter mark (a Bidi_Control), the
    // soft hyphen, the grapheme joiner, the Mongolian vowel separator, the
    // word joiner and invisible operators, and the tag characters.
    0x061c, 0x00ad, 0x034f, 0x180e, 0x2060, 0x2061, 0x2062, 0x2063, 0x2064,
    0xe0000, 0xe0041, 0xe007f,
  ];
  const name = `a${String.fromCodePoint(...codes)}z`;
  const shown = `a${codes.map((c) => (c > 0xffff ? `\\u{${c.toString(16)}}` : `\\u${c.toString(16).padStart(4, "0")}`)).join("")}z`;

  it("in DOT and in the ASCII table", () => {
    const g = new Graph();
    g.addNode(name);
    expect(toDot(g)).toContain(`"${shown}";`);
    expect(toAsciiTable(g)).toContain(shown);
    for (const text of [toDot(g), toAsciiTable(g), toMermaid(g)]) {
      expect(codes.filter((c) => text.includes(String.fromCodePoint(c)))).toEqual([]);
    }
  });

  it("and the variation selectors too, which a red team showed can hide data", () => {
    const g = new Graph();
    g.addNode("\u2764\ufe0f");
    g.addNode("x\u{e0100}y");
    expect(toDot(g)).toContain('"\u2764\\ufe0f"');
    expect(toDot(g)).toContain('"x\\u{e0100}y"');
  });
});
