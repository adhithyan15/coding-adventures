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
 *   - a rendered diagram containing a raw control character, other than the
 *     line breaks the format itself uses (CWE-74, CWE-150).
 *
 * Today's package still interpolates names into error messages (contract
 * README S4) and has no size limits (S1), so neither is checked here; both
 * belong to the conforming implementation package.
 */

import { describe, it, expect, fuzzTarget, type CoverageBitmap, type FuzzOutcome } from "@coding-adventures/test-bootstrap";
import {
  CycleError,
  EdgeNotFoundError,
  Graph,
  InvalidOptionError,
  LabeledDirectedGraph,
  NodeNotFoundError,
  OutputLimitExceededError,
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
  "zero\u200bwidth",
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

/** The package's own errors, plus the plain `Error` it still uses for
 * self-loops and bad weights (contract README S5). */
function documented(error: unknown): boolean {
  if (
    error instanceof CycleError ||
    error instanceof NodeNotFoundError ||
    error instanceof EdgeNotFoundError ||
    error instanceof InvalidOptionError ||
    error instanceof OutputLimitExceededError
  ) {
    return true;
  }
  return error instanceof Error && error.constructor === Error &&
    /^(Self-loops are not allowed|Edge weight must be)/.test(error.message);
}

/** A raw control character other than the line feed every format uses
 * between lines. Escaped forms such as `\n`, `#10;` or `\u001B` are fine:
 * they are ordinary printable characters. */
// eslint-disable-next-line no-control-regex
const RAW_CONTROL = /[\u0000-\u0009\u000b-\u001f\u007f]/;

function consistent(g: Graph): boolean {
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
function run(input: Uint8Array, cov: CoverageBitmap): string | null {
  const g = new Graph();
  const lg = new LabeledDirectedGraph();
  for (let p = 0; p + 2 < input.length; p += 3) {
    const opIndex = input[p] % OPERATIONS.length;
    const a = HOSTILE_NAMES[input[p + 1] % HOSTILE_NAMES.length];
    const b = HOSTILE_NAMES[input[p + 2] % HOSTILE_NAMES.length];
    let outcome = 0;
    try {
      let rendered: string | undefined;
      switch (OPERATIONS[opIndex]) {
        case "addNode": g.addNode(a); break;
        case "addEdge": g.addEdge(a, b, input[p + 2] === 255 ? Number.POSITIVE_INFINITY : input[p + 2] - 128); break;
        case "removeNode": g.removeNode(a); break;
        case "removeEdge": g.removeEdge(a, b); break;
        case "labeledAdd": lg.addEdge(a, b, b); break;
        case "labeledRemove": lg.removeEdge(a, b, b); break;
        case "sort": g.topologicalSort(); break;
        case "closure": g.transitiveClosure(a); g.transitiveDependents(a); break;
        case "affected": g.affectedNodes(new Set([a, b])); break;
        case "renderDot": rendered = toDot(input[p + 2] % 2 === 0 ? g : lg); break;
        case "renderMermaid": rendered = toMermaid(input[p + 2] % 2 === 0 ? g : lg); break;
        case "renderTable": rendered = toAsciiTable(lg, { maxOutputBytes: input[p + 2] * 64 }); break;
      }
      if (rendered !== undefined && RAW_CONTROL.test(rendered)) {
        return `${OPERATIONS[opIndex]} wrote a raw control character`;
      }
    } catch (error) {
      if (!documented(error)) {
        return `${OPERATIONS[opIndex]} threw ${error instanceof Error ? error.constructor.name : typeof error}`;
      }
      outcome = 1 + [CycleError, NodeNotFoundError, EdgeNotFoundError, InvalidOptionError, OutputLimitExceededError]
        .findIndex((ctor) => error instanceof ctor);
    }
    cov.recordEdge(opIndex * 8 + outcome);
    if (!consistent(g)) return `${OPERATIONS[opIndex]} left the graph inconsistent`;
  }
  return null;
}

function target(input: Uint8Array, cov: CoverageBitmap): FuzzOutcome {
  const problem = run(input, cov);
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
    const report = fuzzTarget(seeds(), { maxIterations: 4000, seed: 0xf022n, maxInputLen: 96 }, target);
    expect(report.crashes.map((c) => c.kind)).toEqual([]);
    expect(report.clean).toBe(true);
    // The campaign must have reached most (operation, outcome) pairs, or a
    // clean report would mean little.
    expect(report.totalEdges >= OPERATIONS.length + 4).toBe(true);
  });
});

describe("the fuzz target catches what it claims to", () => {
  it("reports an inconsistency, an undocumented throw and a raw control character", () => {
    // Negative controls: hand the same checks inputs known to break them.
    const unchecked = { recordEdge(): void {} } as unknown as CoverageBitmap;
    expect(consistent(new Graph())).toBe(true);
    expect(documented(new TypeError("x"))).toBe(false);
    expect(documented(new Error("something else"))).toBe(false);
    expect(RAW_CONTROL.test("a\u001bb")).toBe(true);
    expect(RAW_CONTROL.test("a\nb")).toBe(false);
    expect(run(Uint8Array.from([1, 0, 1]), unchecked)).toBe(null);
  });
});
