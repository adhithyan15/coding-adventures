/**
 * fuzz.test.ts -- coverage-guided fuzzing of whole operation sequences
 * ====================================================================
 *
 * The property tests feed the package well-formed calls. A fuzzer feeds it
 * whatever a mutated byte string decodes to (VER31d F5b), including the
 * hostile names the contract worries about: empty names, control characters,
 * a lone UTF-16 surrogate, right-to-left override marks, `__proto__`, and
 * long names.
 *
 * How bytes become calls. Every three bytes are one operation:
 *
 *     byte 0  which operation (taken modulo the number of operations)
 *     byte 1  first name, as an index into HOSTILE_NAMES
 *     byte 2  second name (or a weight, or a render budget)
 *
 * so every byte string is a valid program, and mutating one byte changes one
 * call. The fuzzer (`test-bootstrap`'s `fuzzTarget`) keeps inputs that reach
 * new (operation, outcome) pairs and mutates those further.
 *
 * What counts as a crash -- anything outside the package's documented
 * behaviour:
 *
 *   - an exception that is not one of the package's errors: `TypeError`,
 *     `RangeError` from deep recursion, and so on;
 *   - the graph's own views disagreeing after any call (an edge whose end is
 *     not a node, a successor that is not mirrored as a predecessor);
 *   - a rendered diagram containing a raw character the package promises to
 *     escape: C0 and C1 controls, zero-width characters, U+2028/U+2029 and
 *     the bidirectional overrides and isolates (CWE-74, CWE-150);
 *   - a rendered diagram with more or fewer lines than the same graph built
 *     from plain names (`s0`, `s1`, ..). A raw line feed inside a name is the
 *     main way to inject into DOT or Mermaid, and it cannot be seen line by
 *     line, so every program also runs on a twin graph whose names are safe
 *     and the two renderings are compared.
 *
 * Today's package still interpolates names into error messages (contract
 * README S4) and has no size limits (S1), so neither is checked here; both
 * belong to the conforming implementation package.
 */

import { describe, it, expect, fuzzTarget, type CoverageBitmap, type FuzzOutcome } from "@coding-adventures/test-bootstrap";
import {
  DirectedGraphError,
  Graph,
  GraphErrorCode,
  LabeledDirectedGraph,
  SelfLoopError,
  toAsciiTable,
  toDot,
  toMermaid,
} from "@coding-adventures/directed-graph/src/index.js";

/** Names chosen to break naive code. Index 0 is ordinary on purpose, so
 * the zero bytes a mutator likes to write still build interesting graphs. */
const HOSTILE_NAMES = [
  "a",
  "b",
  "",
  "\u0000",
  "line\nbreak",
  "tab\tand\rreturn",
  "\u001b[2Jclear",
  "\ud800",
  "rtl\u202eetirw",
  "zero\u200bwidth", "arabic\u061cmark", "tag\u{e0041}text", "word\u2060joiner",
  "__proto__",
  "constructor",
  "quote\"back\\slash",
  "pipe|comma,",
  "-",
  "x".repeat(300),
] as const;

const OPERATIONS = [
  "addNode",
  "addEdge",
  "removeNode",
  "removeEdge",
  "labeledAdd",
  "labeledRemove",
  "sort",
  "closure",
  "affected",
  "renderDot",
  "renderMermaid",
  "renderTable",
] as const;

/** The package's own errors: every refusal is a DirectedGraphError with one
 * of the contract's fourteen codes (contract S5). Anything else -- a
 * TypeError, a RangeError from a deep stack, a plain Error -- is a crash. */
function documented(error: unknown): boolean {
  return error instanceof DirectedGraphError &&
    Object.values(GraphErrorCode).includes((error as DirectedGraphError).code);
}

/** Every character the package's renderers promise to escape, except the
 * line feed that joins lines (checked by counting lines instead). Escaped
 * forms such as `\n`, `#10;` or `\u001b` are ordinary printable text. */
// eslint-disable-next-line no-control-regex
const RAW_CONTROL =
  /[\u{0}-\u{9}\u{b}-\u{1f}\u{7f}-\u{9f}\u{ad}\u{34f}\u{61c}\u{180e}\u{200b}-\u{200f}\u{2028}-\u{202e}\u{2060}-\u{2064}\u{2066}-\u{2069}\u{feff}\u{e0000}-\u{e007f}]/u;

/** The safe twin of a hostile name: distinct names stay distinct, so the
 * twin graph has exactly the same shape. */
const SAFE_NAMES = HOSTILE_NAMES.map((_, i) => `s${i}`);

/** The views `consistent` reads, so a test can hand it a broken fake. */
export interface GraphViews {
  readonly size: number;
  nodes(): string[];
  edges(): readonly (readonly [string, string, ...unknown[]])[];
  successors(node: string): string[];
  predecessors(node: string): string[];
}

/** Returns a problem with one rendering, given the same rendering of the
 * safe twin graph, or `null`. */
export function inspectRendered(rendered: string, twin: string): string | null {
  if (RAW_CONTROL.test(rendered)) return "wrote a raw control character";
  if (rendered.split("\n").length !== twin.split("\n").length) return "wrote a different number of lines than its safe twin";
  return null;
}

/** A label attribute holding `text` on the graph's first node, if any. The
 * twin's first node may be a different node (safe names sort differently),
 * but only the number of lines is compared, and one attribute on one node
 * adds the same lines wherever it goes. */
function attrsFor(g: { nodes(): string[] }, text: string): Map<string, { label: string }> {
  const first = g.nodes()[0];
  return first === undefined ? new Map() : new Map([[first, { label: text }]]);
}

/** Runs `fn`, returning what it threw, or `undefined`. */
function thrownBy(fn: () => void): unknown {
  try {
    fn();
    return undefined;
  } catch (error) {
    return error;
  }
}

function consistent(g: GraphViews): boolean {
  const nodes = new Set(g.nodes());
  if (nodes.size !== g.size) return false;
  for (const [a, b] of g.edges()) {
    if (!nodes.has(a) || !nodes.has(b)) return false;
    if (!g.successors(a).includes(b) || !g.predecessors(b).includes(a)) return false;
  }
  return true;
}

/** Runs one decoded program. Returns a description of the first
 * undocumented behaviour, or `null` when everything stayed in bounds. */
function run(
  input: Uint8Array,
  cov: CoverageBitmap,
  inspect: (rendered: string, twin: string) => string | null = inspectRendered,
): string | null {
  const g = new Graph();
  const lg = new LabeledDirectedGraph();
  const twinG = new Graph();
  const twinLg = new LabeledDirectedGraph();
  for (let p = 0; p + 2 < input.length; p += 3) {
    const opIndex = input[p] % OPERATIONS.length;
    const ai = input[p + 1] % HOSTILE_NAMES.length;
    const bi = input[p + 2] % HOSTILE_NAMES.length;
    const a = HOSTILE_NAMES[ai];
    const b = HOSTILE_NAMES[bi];
    const weight = input[p + 2] === 255 ? Number.POSITIVE_INFINITY : input[p + 2] - 128;
    // The twin gets the same structural change with safe names -- but only
    // once the hostile graph has ACCEPTED it. Hostile names are now often
    // refused (contract S2: control characters, "", lone surrogates, an
    // over-long label), and a refused call must change nothing, so the twin
    // must not change either; the two graphs keep exactly the same shape.
    const mirror = (): void => {
      const [sa, sb] = [SAFE_NAMES[ai], SAFE_NAMES[bi]];
      switch (OPERATIONS[opIndex]) {
        case "addNode": twinG.addNode(sa); break;
        case "addEdge": twinG.addEdge(sa, sb, weight); break;
        case "removeNode": twinG.removeNode(sa); break;
        case "removeEdge": twinG.removeEdge(sa, sb); break;
        case "labeledAdd": twinLg.addEdge(sa, sb, sb); break;
        case "labeledRemove": twinLg.removeEdge(sa, sb, sb); break;
        default: break;
      }
    };
    let outcome = 0;
    try {
      let rendered: string | undefined;
      let twin = "";
      const plain = input[p + 2] % 2 === 0;
      switch (OPERATIONS[opIndex]) {
        case "addNode": g.addNode(a); break;
        case "addEdge": g.addEdge(a, b, weight); break;
        case "removeNode": g.removeNode(a); break;
        case "removeEdge": g.removeEdge(a, b); break;
        case "labeledAdd": lg.addEdge(a, b, b); break;
        case "labeledRemove": lg.removeEdge(a, b, b); break;
        case "sort": g.topologicalSort(); break;
        case "closure": g.transitiveClosure(a); g.transitiveDependents(a); break;
        case "affected": g.affectedNodes(new Set([a, b])); break;
        case "renderDot":
          // The graph name and attribute values take free text, control
          // characters included (contract S2 restricts only names and
          // labels), so the hostile text goes there too.
          rendered = toDot(plain ? g : lg, { name: a, nodeAttrs: attrsFor(plain ? g : lg, b) });
          twin = toDot(plain ? twinG : twinLg, {
            name: SAFE_NAMES[ai],
            nodeAttrs: attrsFor(plain ? twinG : twinLg, SAFE_NAMES[bi]),
          });
          break;
        case "renderMermaid":
          rendered = toMermaid(plain ? g : lg);
          twin = toMermaid(plain ? twinG : twinLg);
          break;
        case "renderTable":
          rendered = toAsciiTable(lg, { maxOutputBytes: input[p + 2] * 64 });
          twin = toAsciiTable(twinLg);
          break;
      }
      if (rendered === undefined) {
        // The hostile call succeeded; a safe twin that then refuses means the
        // package treated two graphs of the same shape differently.
        if (thrownBy(mirror) !== undefined) return `${OPERATIONS[opIndex]} accepted a hostile name its safe twin was refused`;
      } else {
        const problem = inspect(rendered, twin);
        if (problem !== null) return `${OPERATIONS[opIndex]} ${problem}`;
      }
    } catch (error) {
      if (!documented(error)) {
        return `${OPERATIONS[opIndex]} threw ${error instanceof Error ? error.constructor.name : typeof error}`;
      }
      // One coverage edge per (operation, error code): codes run 1..14.
      outcome = Object.values(GraphErrorCode).indexOf((error as DirectedGraphError).code) + 1;
    }
    cov.recordEdge(opIndex * 16 + outcome);
    if (!consistent(g)) return `${OPERATIONS[opIndex]} left the graph inconsistent`;
  }
  return null;
}

function target(
  input: Uint8Array,
  cov: CoverageBitmap,
  inspect: (rendered: string, twin: string) => string | null = inspectRendered,
): FuzzOutcome {
  const problem = run(input, cov, inspect);
  return problem === null ? { status: "pass" } : { status: "crash", kind: problem, frames: [problem] };
}

/** Seeds: one per operation on hostile names, plus a cycle and a chain. */
function seeds(): Uint8Array[] {
  const out: Uint8Array[] = [];
  for (let op = 0; op < OPERATIONS.length; op++) {
    out.push(Uint8Array.from([1, 0, 1, 1, 1, 0, op, 3, 8]));
  }
  out.push(Uint8Array.from([1, 0, 1, 1, 1, 2, 1, 2, 0, 6, 0, 0]));
  return out;
}

describe("fuzzing operation sequences on hostile names", () => {
  it("finds no undocumented exception, inconsistency or raw control character", () => {
    const report = fuzzTarget(seeds(), { maxIterations: 4000, seed: 0xf022n, maxInputLen: 96 }, (input, cov) => target(input, cov));
    expect(report.crashes.map((c) => c.kind)).toEqual([]);
    expect(report.clean).toBe(true);
    // The campaign must have reached most (operation, outcome) pairs, or a
    // clean report would mean little.
    expect(report.totalEdges >= OPERATIONS.length + 4).toBe(true);
  });
});

describe("the fuzz target catches what it claims to", () => {
  const unchecked = { recordEdge(): void {} } as unknown as CoverageBitmap;

  it("flags every class of raw character the package promises to escape", () => {
    for (const ch of ["\u0000", "\u001b", "\r", "\u007f", "\u0085", "\u200b", "\u2028", "\u202e", "\u2066", "\ufeff", "\u061c", "\u{e0041}"]) {
      expect(inspectRendered(`a${ch}b`, "ab")).toBe("wrote a raw control character");
    }
    expect(inspectRendered("a\\u202eb #8238; \\n", "x")).toBe(null);
  });

  it("flags a line feed injected into a name, by comparing with the safe twin", () => {
    expect(inspectRendered('    "line\nbreak";', '    "s4";')).toBe("wrote a different number of lines than its safe twin");
    expect(inspectRendered("a\nb", "c\nd")).toBe(null);
  });

  it("flags graph views that disagree", () => {
    const fake = (edges: [string, string][]): GraphViews => ({
      size: 1,
      nodes: () => ["a"],
      edges: () => edges,
      successors: () => [],
      predecessors: () => [],
    });
    expect(consistent(fake([]))).toBe(true);
    expect(consistent(fake([["a", "ghost"]]))).toBe(false);
    expect(consistent({ ...fake([]), size: 2 })).toBe(false);
    expect(consistent(new Graph())).toBe(true);
  });

  it("refuses undocumented exceptions", () => {
    expect(documented(new TypeError("x"))).toBe(false);
    expect(documented(new Error("something else"))).toBe(false);
    expect(documented(new Error("self-loops are not allowed in this graph"))).toBe(false);
    expect(documented(new SelfLoopError())).toBe(true);
  });

  it("turns a flagged rendering into a crash, end to end", () => {
    // A render program (renderDot on one node) with an inspector that flags
    // everything must come back as a crash; with the real inspector, clean.
    const program = Uint8Array.from([0, 0, 0, OPERATIONS.indexOf("renderDot"), 0, 0]);
    expect(run(program, unchecked)).toBe(null);
    const outcome = target(program, unchecked, () => "planted");
    expect(outcome.status).toBe("crash");
    expect(run(program, unchecked, () => "planted")).toBe("renderDot planted");
  });
});
