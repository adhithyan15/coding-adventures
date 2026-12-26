/**
 * visualization.ts -- Graph Visualization in Multiple Formats
 * ===========================================================
 *
 * This module converts directed graphs into human-readable text formats.
 * It supports three output formats, each serving a different purpose:
 *
 * 1. **DOT format** (Graphviz) -- the industry standard for graph
 *    visualization. Paste the output into https://dreampuf.github.io/GraphvizOnline/
 *    or pipe it to `dot -Tpng` to get a rendered image.
 *
 * 2. **Mermaid format** -- a lightweight alternative that renders directly
 *    in GitHub Markdown, Notion, and many other tools. Wrap the output in
 *    a ```mermaid code fence and it just works.
 *
 * 3. **ASCII table** -- a plain-text representation for terminal output.
 *    For labeled graphs, this produces a transition table (like an FSM
 *    state table). For unlabeled graphs, it produces an adjacency list.
 *
 * Why three formats?
 * ------------------
 *
 * Each format has a sweet spot:
 *
 * - DOT is the most powerful: it supports node shapes, colors, subgraphs,
 *   and precise layout control. Use it when you need publication-quality
 *   diagrams or complex styling.
 *
 * - Mermaid is the most convenient: it renders inline in documentation
 *   without any external tools. Use it for README files and wikis.
 *
 * - ASCII tables are the most portable: they work everywhere, including
 *   log files, emails, and terminals without Unicode support. Use them
 *   for debugging and quick inspection.
 *
 * Type detection
 * --------------
 *
 * We use `instanceof LabeledDirectedGraph` to distinguish between the two
 * graph types at runtime. This works because LabeledDirectedGraph is a
 * concrete class, not an interface — JavaScript's prototype chain gives us
 * reliable runtime type checking here.
 *
 * When a LabeledDirectedGraph is detected, we extract edge labels and
 * include them in the output. When a plain Graph is detected, we omit
 * label information entirely.
 *
 * Names and labels are data, never syntax
 * ---------------------------------------
 *
 * A node name can be any string -- it might come from a file name, a web
 * form or a package manifest. Each output format is a small language, so a
 * name pasted into it unchanged can add nodes, edges, links or rows of its
 * own (CWE-74, injection). Every renderer therefore escapes every name and
 * label by the rules of its own format, described above each one. The
 * contract is section 7 of
 * code/specs/contracts/directed-graph/directed-graph.warrant.
 *
 * Escaping only makes the text safe as DOT, Mermaid or a table. A consumer
 * that puts the text into HTML must still HTML-encode it, and Mermaid should
 * run with `securityLevel: "strict"`.
 */

import { Graph, HARD_LIMITS, isGraph } from "./graph.js";
import {
  InvalidOptionError,
  NodeNotFoundError,
  OutputLimitExceededError,
} from "./errors.js";
import { guarded, readFields, safeMeter } from "./input.js";
import { isValidName, isWellFormed, sortedText, utf8Length } from "./text.js";

export { InvalidOptionError, OutputLimitExceededError } from "./errors.js";
import { isLabeledGraph, LabeledDirectedGraph } from "./labeled-graph.js";

// ---------------------------------------------------------------------------
// DOT format options
// ---------------------------------------------------------------------------

/**
 * Options for DOT output.
 *
 * - `name`: The graph name (appears as `digraph "<name>" { ... }`).
 *   Defaults to "G", which is the conventional placeholder name.
 *
 * - `nodeAttrs`: Per-node DOT attributes. For example, to make a node
 *   a doublecircle (indicating an accepting state in an FSM), pass:
 *   `new Map([["unlocked", { shape: "doublecircle" }]])`.
 *   The attribute names come from a fixed list: `shape`, `color`,
 *   `fillcolor`, `fontcolor`, `style`, `label`, `penwidth`, `peripheries`.
 *   Anything else (`URL` and `href` above all) is an `InvalidOptionError`.
 *
 * - `initial`: If set, adds an invisible start node with an arrow to
 *   this node. This is the standard way to mark the initial state in
 *   FSM diagrams.
 *
 * - `rankdir`: Layout direction. "LR" means left-to-right, "TB" means
 *   top-to-bottom. Defaults to "LR" because horizontal layouts tend to
 *   be more readable for state machines and dependency chains.
 */
export interface DotOptions {
  name?: string;
  nodeAttrs?: Map<string, Record<string, string>>;
  initial?: string;
  rankdir?: "LR" | "TB";
  /** The largest output, in UTF-8 bytes, that will be built. Default 16 MiB,
   * at most 256 MiB. Over it: `OutputLimitExceededError`. */
  maxOutputBytes?: number;
}

// ---------------------------------------------------------------------------
// Mermaid format options
// ---------------------------------------------------------------------------

/**
 * Options for Mermaid output.
 *
 * - `direction`: Flow direction. "LR" for left-to-right, "TD" for
 *   top-down. Defaults to "LR".
 *
 * - `initial`: If set, adds an invisible start marker pointing to this
 *   node, using Mermaid's circle node syntax. It must name a node in the
 *   graph, or `NodeNotFoundError` is thrown.
 */
export interface MermaidOptions {
  direction?: "LR" | "TD";
  initial?: string;
  /** The largest output, in UTF-8 bytes, that will be built. Default 16 MiB,
   * at most 256 MiB. Over it: `OutputLimitExceededError`. */
  maxOutputBytes?: number;
}

// ---------------------------------------------------------------------------
// ASCII table options
// ---------------------------------------------------------------------------

/**
 * Options for the ASCII table.
 *
 * - `maxOutputBytes`: the largest table, in UTF-8 bytes, that will be built.
 *   A table has one cell per node and label and pads every cell to the widest
 *   one, so its size is not proportional to the graph's. The size is worked
 *   out first; if it is over the limit, `OutputLimitExceededError` is thrown
 *   and nothing is built. Default 16 MiB, at most 256 MiB.
 */
export interface AsciiTableOptions {
  maxOutputBytes?: number;
  /** Counts the characters measured while sizing the table; for tests of
   * CWE-407. Default: counts nothing. */
  meter?: (units: number) => void;
}

const DEFAULT_MAX_OUTPUT_BYTES = 16 * 1024 * 1024;
const HARD_MAX_OUTPUT_BYTES = 256 * 1024 * 1024;

// ---------------------------------------------------------------------------
// Budgets
// ---------------------------------------------------------------------------
//
// Every renderer takes `maxOutputBytes`. A value outside 0..256 MiB is an
// `InvalidOptionError`; an output that would be larger is an
// `OutputLimitExceededError`. (Both live in errors.ts; their messages are
// fixed text, never a caller's input, CWE-209.)
//
// DOT and Mermaid are built line by line, and `Lines` counts bytes as lines
// arrive, so a refused rendering stops as soon as it is over the budget
// instead of first building something huge.

/** The budget option, checked. */
function budgetOf(maxOutputBytes: number | undefined): number {
  // Absent means the default; `null` is not a number, so it is refused.
  const max = maxOutputBytes === undefined ? DEFAULT_MAX_OUTPUT_BYTES : maxOutputBytes;
  if (!(Number.isSafeInteger(max) && max >= 0 && max <= HARD_MAX_OUTPUT_BYTES)) {
    throw new InvalidOptionError();
  }
  return max;
}

/** Lines joined by "\n" with no final newline, refused past the budget. */
class Lines {
  private readonly lines: string[] = [];
  private bytes = -1; // n lines have n - 1 separators

  constructor(private readonly max: number) {}

  push(line: string): void {
    this.bytes += utf8Length(line) + 1;
    if (this.bytes > this.max) throw new OutputLimitExceededError();
    this.lines.push(line);
  }

  /** The bytes the next line may still take. */
  room(): number {
    return this.max - this.bytes - 1;
  }

  join(): string {
    return this.lines.join("\n");
  }
}

// ---------------------------------------------------------------------------
// Helper: the edges a diagram draws
// ---------------------------------------------------------------------------
//
// DOT and Mermaid draw one arrow per (from, to) pair. For a labeled graph the
// arrow carries all the labels of that pair, joined with ", ".

/** One arrow: its ends, and its combined label if it has one. */
type Arrow = readonly [from: string, to: string, labels: readonly string[] | undefined];

/**
 * The arrows of a graph, sorted by (from, to) so that the output does not
 * depend on the order in which edges were added.
 */
function arrows(graph: Snapshot): Arrow[] {
  if (!graph.labeled) {
    // `edges()` is already in canonical order of (from, to).
    return graph.edges.map(([from, to]) => [from, to, undefined]);
  }

  // `edges()` is sorted by (from, to, label), so the labels of one pair are
  // next to each other. We compare both names rather than a joined key, which
  // two different pairs could share (CWE-1289).
  const grouped: { from: string; to: string; labels: string[] }[] = [];
  for (const [from, to, label] of graph.edges) {
    const last = grouped[grouped.length - 1];
    if (last !== undefined && last.from === from && last.to === to) {
      last.labels.push(label as string);
    } else {
      grouped.push({ from, to, labels: [label as string] });
    }
  }
  // The labels stay a list: joining them first would build one string as long
  // as every label of the pair together, before the budget is consulted.
  return grouped.map(({ from, to, labels }) => [from, to, labels]);
}

// ---------------------------------------------------------------------------
// Helper: escaping within the budget
// ---------------------------------------------------------------------------
//
// Escaping never makes text shorter. So a piece whose RAW size already passes
// the room left is refused before it is escaped, and the pieces of a long
// label are escaped one at a time against a running count. No string longer
// than the budget is ever escaped or joined, however many labels a pair has:
// a quarter of a million labels made only of quotes used to be joined and
// escaped in one call, which aborted the whole process (CWE-400).
//
//   pieces ["a", "b\"c"], sep ", ", room 8
//     "a"     raw 1 <= 8   escaped "a"      used 1
//     ", "                                  used 3
//     "b\"c"  raw 3 <= 5   escaped "b\\\"c"   used 7  -> "a, b\\\"c"

/**
 * One label of a joined arrow label. The labels of a pair are joined with
 * ", ", so a comma inside a label is written "\," (and a backslash "\\"),
 * as the ASCII table already does: otherwise one label "a, b" drew exactly
 * like the two labels "a" and "b".
 */
function labelText(label: string): string {
  return label.replace(/[\\,]/g, "\\$&");
}

/** Escapes each piece and joins them with `separator`, refusing with
 * OutputLimitExceededError the moment the result would pass `room` bytes. */
function escapeWithin(
  pieces: readonly string[],
  separator: string,
  escape: (text: string) => string,
  room: number,
): string {
  const out: string[] = [];
  let used = 0;
  const sepBytes = utf8Length(separator);
  for (const piece of pieces) {
    if (out.length > 0) used += sepBytes;
    if (used + utf8Length(piece) > room) throw new OutputLimitExceededError();
    const escaped = escape(piece);
    used += utf8Length(escaped);
    if (used > room) throw new OutputLimitExceededError();
    out.push(escaped);
  }
  return out.join(separator);
}

// ---------------------------------------------------------------------------
// Helper: control characters
// ---------------------------------------------------------------------------
//
// A newline inside a name would start a new line of output, and a character
// that is invisible or reorders the text around it could make a diagram or
// table read differently from what it says (the "Trojan Source" attack). So
// every code point in any of these Unicode classes is written as a visible
// escape -- `\uXXXX` in the BMP, `\u{XXXXX}` above it, `\n` and `\r`:
//
//   Cc                          C0 and C1 controls
//   Cf                          format characters: soft hyphen, zero-width
//                               space and joiners, LRM/RLM/ALM, the bidi
//                               embeddings, overrides and isolates, the
//                               invisible operators, tag characters, ...
//   Zl, Zp                      U+2028 and U+2029
//   Cs                          a lone surrogate (names refuse them; this
//                               is a second line of defence)
//   Default_Ignorable_Code_Point the rest of what renders as nothing: Hangul
//                               fillers, variation selectors, ...
//   Bidi_Control                (all in Cf today; listed for the intent)
//
// The list used to be written out by hand. A red team found 4,054 code
// points it missed, among them the Hangul filler U+3164 ("pay" and "pay\u3164"
// looked alike) and the variation selectors U+E0100.. that can hide data the
// way tag characters do. Emoji that use a variation selector or a joiner are
// therefore shown with the escape; a diagram is a debugging view, and a
// visible escape there is the safe trade.
//
// Callers must already have doubled any backslash, so that a real newline
// (`\n`) cannot be confused with a backslash followed by "n" (`\\n`).

//
// A third review added what still looked like nothing or like something
// else: every space separator except the ASCII space (U+00A0, U+1680,
// U+2000..U+200A, U+202F, U+205F, U+3000 -- category Zs, a closed list since
// Unicode 4), the Braille blank U+2800, the object replacement character
// U+FFFC, private-use code points (Co) and unassigned ones (Cn, noncharacters
// included). A combining mark (M) is escaped when it starts the text or
// follows an escape, where it would otherwise attach to a quote, a bar or the
// last letter of `\uXXXX`.

const CONTROL_CHARACTERS =
  /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Cs}\p{Co}\p{Cn}\p{Default_Ignorable_Code_Point}\p{Bidi_Control}\u00a0\u1680\u2000-\u200a\u202f\u205f\u3000\u2800\ufffc]/gu;

/** A combining mark of any kind. */
const MARK = /[\p{M}]/u;

function escapeOne(ch: string): string {
  if (ch === "\n") return "\\n";
  if (ch === "\r") return "\\r";
  const code = ch.codePointAt(0) as number;
  return code > 0xffff ? `\\u{${code.toString(16)}}` : `\\u${code.toString(16).padStart(4, "0")}`;
}

function escapeControls(text: string): string {
  // Text with no combining mark needs one pass.
  if (!MARK.test(text)) return text.replace(CONTROL_CHARACTERS, escapeOne);
  // Otherwise walk it by code point, so a mark at the start or after an
  // escape is escaped too. (`replace` with a global expression always starts
  // at index 0, so reusing CONTROL_CHARACTERS per character is safe.)
  let out = "";
  let afterEscape = true;
  for (const ch of text) {
    const escaped = ch.replace(CONTROL_CHARACTERS, escapeOne);
    if (escaped !== ch || (afterEscape && MARK.test(ch))) {
      out += escaped === ch ? escapeOne(ch) : escaped;
      afterEscape = true;
    } else {
      out += ch;
      afterEscape = false;
    }
  }
  return out;
}

// ---------------------------------------------------------------------------
// Helper: DOT quoting
// ---------------------------------------------------------------------------
//
// The DOT grammar allows an ID to be a bare word, a number, a double-quoted
// string or an HTML string `<...>`. We always use the quoted form: inside it
// nothing is a keyword, punctuation is plain text, and `<b>` is not HTML. The
// only characters that need care are the quote, which would end the string,
// and the backslash, which would escape what follows.
//
//   name                 written as
//   -----------------    -----------------------
//   A                    "A"
//   x"; y [URL="z"       "x\"; y [URL=\"z\""
//   <<b>x</b>>           "<<b>x</b>>"
//   C:\new               "C:\\new"

function dotQuote(text: string): string {
  return `"${dotInner(text)}"`;
}

/** What goes between the quotes. */
function dotInner(text: string): string {
  return escapeControls(text.replace(/[\\"]/g, "\\$&"));
}

/** The DOT attributes a caller may set. No `URL`, `href` or `image`. */
const DOT_ATTRIBUTES: ReadonlySet<string> = new Set([
  "color",
  "fillcolor",
  "fontcolor",
  "label",
  "penwidth",
  "peripheries",
  "shape",
  "style",
]);

/**
 * Convert a Record of DOT attributes to the DOT attribute string format.
 *
 * Example: { shape: "circle", color: "red" } -> `[color="red", shape="circle"]`
 *
 * Attribute names must be in `DOT_ATTRIBUTES`; values are always quoted.
 */
/** One node's attributes, copied and checked: sorted [key, value] pairs. */
type DotAttrs = readonly (readonly [string, string])[];

function formatDotAttrs(attrs: DotAttrs): string {
  return `[${attrs.map(([key, value]) => `${key}=${dotQuote(value)}`).join(", ")}]`;
}

/** `Map.prototype.entries`, taken once: it reads a Map's own entries even
 * when a subclass overrides `entries`, `values` or `get`. */
const mapEntries = Map.prototype.entries;

/**
 * Copies `nodeAttrs` into a Map the renderer owns, checking every key and
 * value as it goes: options are refused before nodes are (section 5). Each
 * value is read once and the copy is what gets written, so an attribute
 * cannot pass the check and then change (CWE-367). Anything unreadable is
 * InvalidOptionError.
 */
function copyDotAttrs(nodeAttrs: unknown): Map<unknown, DotAttrs> {
  const refuse = (): InvalidOptionError => new InvalidOptionError();
  return guarded(() => {
    if (!(nodeAttrs instanceof Map)) throw refuse();
    const copy = new Map<unknown, DotAttrs>();
    for (const [node, attrs] of mapEntries.call(nodeAttrs) as IterableIterator<[unknown, unknown]>) {
      if (attrs === null || typeof attrs !== "object") throw refuse();
      const keys = Object.keys(attrs);
      // At most one of each allowed key; more cannot all be allowed.
      if (keys.length > DOT_ATTRIBUTES.size) throw refuse();
      const values = new Map<string, string>();
      for (const key of keys) {
        const value: unknown = (attrs as Record<string, unknown>)[key];
        if (!DOT_ATTRIBUTES.has(key) || !isOptionText(value)) throw refuse();
        values.set(key, value);
      }
      copy.set(node, sortedText(values.keys()).map((key) => [key, values.get(key) as string] as const));
    }
    return copy;
  }, refuse);
}

/** The most bytes a graph name or attribute value may hold. */
const MAX_OPTION_TEXT_BYTES = 4096;

/** A graph name or attribute value: well-formed text (a lone surrogate
 * would be written as a 3-byte U+FFFD, past what the budget counted) of at
 * most 4096 UTF-8 bytes, so that no option alone is long enough to matter. */
function isOptionText(value: unknown): value is string {
  return typeof value === "string" && isWellFormed(value) && utf8Length(value) <= MAX_OPTION_TEXT_BYTES;
}

// ---------------------------------------------------------------------------
// Reading the graph once
// ---------------------------------------------------------------------------
//
// A renderer reads the graph exactly once, into a snapshot, and draws only
// from that. Two reviews showed why it may not simply call `graph.nodes()`:
//
//   - a subclass, or an own property on one instance (`Object.defineProperty
//     (g, "nodes", ..)`), could answer with anything: numbers, objects with
//     their own `replace` that slipped past escaping, edges between nodes
//     that were never declared (Mermaid wrote `undefined --> undefined`);
//   - the `_forward` maps are private only to TypeScript, so a caller could
//     write a non-string name into them directly.
//
// So the snapshot is read through the methods of the frozen prototypes --
// overrides are never called -- inside `guarded`, and every name and label
// in it is checked as section 3 would check it, and every edge's ends must
// be declared nodes. A graph that fails any of this is not a graph this
// package built, and is refused with InvalidOptionError.

/** What a renderer draws. Edges are in canonical order; `label` is set
 * exactly when the graph is labeled. */
interface Snapshot {
  readonly labeled: boolean;
  readonly nodes: readonly string[];
  readonly nodeSet: ReadonlySet<string>;
  readonly edges: readonly (readonly [string, string, string | undefined])[];
}

/** The real methods, taken once from the frozen prototypes. */
const graphNodes = Graph.prototype.nodes;
const graphEdges = Graph.prototype.edges;
const labeledNodes = LabeledDirectedGraph.prototype.nodes;
const labeledEdges = LabeledDirectedGraph.prototype.edges;

function readGraph(graph: unknown): Snapshot {
  const labeled = isLabeledGraph(graph);
  if (!labeled && !isGraph(graph)) throw new InvalidOptionError();
  const refuse = (): InvalidOptionError => new InvalidOptionError();
  return guarded(() => {
    const names: unknown[] = labeled
      ? labeledNodes.call(graph as LabeledDirectedGraph)
      : graphNodes.call(graph as Graph);
    const nodeSet = new Set<string>();
    for (const name of names) {
      if (!isValidName(name, HARD_LIMITS.maxNameBytes) || nodeSet.has(name)) throw refuse();
      nodeSet.add(name);
    }
    const raw: unknown[][] = labeled
      ? labeledEdges.call(graph as LabeledDirectedGraph)
      : graphEdges.call(graph as Graph);
    const edges: [string, string, string | undefined][] = [];
    for (const edge of raw) {
      const [from, to, label] = [edge[0], edge[1], labeled ? edge[2] : undefined];
      if (typeof from !== "string" || !nodeSet.has(from)) throw refuse();
      if (typeof to !== "string" || !nodeSet.has(to)) throw refuse();
      if (labeled && !isValidName(label, HARD_LIMITS.maxLabelBytes)) throw refuse();
      edges.push([from, to, label as string | undefined]);
    }
    return { labeled, nodes: [...nodeSet], nodeSet, edges };
  }, refuse);
}

// ===========================================================================
// toDot -- Graphviz DOT format
// ===========================================================================
//
// The DOT language is the standard input format for Graphviz, the most
// widely used graph visualization toolkit. A DOT file describes a graph
// using a simple text syntax:
//
//   digraph "G" {
//       "A" -> "B";
//       "B" -> "C";
//   }
//
// For labeled graphs, edges get label attributes:
//
//   "A" -> "B" [label="coin"];
//
// If multiple labels exist on the same edge pair, we combine them:
//
//   "A" -> "B" [label="coin, push"];
//
// The `initial` option adds a special invisible node that points to the
// initial state, which is the standard way to draw FSM diagrams:
//
//   "" [shape="none"];
//   "" -> "locked";

/**
 * Convert a graph to Graphviz DOT format.
 *
 * Works with both `Graph` and `LabeledDirectedGraph`. For labeled graphs,
 * edge labels are included as DOT edge attributes.
 *
 * @param graph - The graph to convert
 * @param options - DOT rendering options
 * @returns A string containing valid DOT source code
 *
 * @example
 * ```typescript
 * const g = new Graph();
 * g.addEdge("A", "B");
 * console.log(toDot(g));
 * // digraph "G" {
 * //     rankdir=LR;
 * //     "A";
 * //     "B";
 * //     "A" -> "B";
 * // }
 * ```
 */
export function toDot(
  graph: Graph | LabeledDirectedGraph,
  options?: DotOptions
): string {
  const snap = readGraph(graph);
  // Each option is read once (input.ts), then defaults apply.
  const o = readFields(options, ["name", "rankdir", "nodeAttrs", "initial", "maxOutputBytes"], () => new InvalidOptionError());
  const name = o?.name ?? "G";
  const rankdir = o?.rankdir ?? "LR";
  const initial = o?.initial;

  // Section 5: options first, then unknown nodes, then the budget.
  // `rankdir` is written bare, so an untyped caller must not choose its text.
  if (rankdir !== "LR" && rankdir !== "TB") throw new InvalidOptionError();
  if (!isOptionText(name)) throw new InvalidOptionError();
  const nodeAttrs = copyDotAttrs(o?.nodeAttrs ?? new Map());
  const max = budgetOf(o?.maxOutputBytes as number | undefined);
  // `initial` must name a node, or the arrow would silently create one; and
  // attributes for a node that is not there are a caller's mistake.
  if (initial !== undefined && (typeof initial !== "string" || !snap.nodeSet.has(initial))) {
    throw new NodeNotFoundError();
  }
  for (const node of nodeAttrs.keys()) {
    if (typeof node !== "string" || !snap.nodeSet.has(node)) throw new NodeNotFoundError();
  }

  // Build the DOT output line by line. The start marker is the node "",
  // which no name can equal (names are never empty).
  const lines = new Lines(max);
  lines.push(`digraph ${dotQuote(name)} {`);
  lines.push(`    rankdir=${rankdir};`);

  // If there's an initial state, add the invisible start node.
  // The empty string "" is a common DOT convention for invisible nodes.
  if (initial !== undefined) {
    lines.push(`    "" [shape="none"];`);
    lines.push(`    "" -> ${dotQuote(initial as string)};`);
  }

  // Emit node declarations (sorted for deterministic output).
  for (const node of snap.nodes) {
    const attrs = nodeAttrs.get(node);
    const suffix = attrs === undefined ? "" : ` ${formatDotAttrs(attrs)}`;
    lines.push(`    ${dotQuote(node)}${suffix};`);
  }

  // Emit edges (sorted for deterministic output).
  for (const [from, to, labels] of arrows(snap)) {
    const head = `    ${dotQuote(from)} -> ${dotQuote(to)}`;
    const suffix = labels === undefined
      ? ""
      : ` [label="${escapeWithin(labels, ", ", (label) => dotInner(labelText(label)), lines.room() - utf8Length(head))}"]`;
    lines.push(`${head}${suffix};`);
  }

  lines.push("}");
  return lines.join();
}

// ===========================================================================
// toMermaid -- Mermaid flowchart format
// ===========================================================================
//
// Mermaid is a JavaScript-based diagramming tool that renders directly
// in Markdown. The syntax for a flowchart is:
//
//   graph LR
//       n0["A"]
//       n1["B"]
//       n0 --> n1
//
// For labeled edges:
//
//   n0 -->|"coin"| n1
//
// Mermaid is popular because GitHub, GitLab, and many documentation tools
// render it natively -- no external tools needed.
//
// Why `n0` and `n1` instead of the node names? A Mermaid node id has no
// quoting form at all: a name containing a space, an arrow or a newline
// becomes syntax, and a line such as `click A "javascript:..."` adds a live
// link to the diagram. So the ids are numbers we generate (in sorted name
// order), and each real name appears only as a quoted label, where every
// character outside `A-Z a-z 0-9 space _ . -` is written as an entity code
// `#<decimal>;`. A quote, a newline, `|`, `:` and `;` can therefore never
// appear literally, and Mermaid still displays them.
//
// Every node gets a declaration line, so that a node without edges is drawn.

/** A quoted Mermaid label: `a|b` becomes `"a#124;b"`. */
function mermaidQuote(text: string): string {
  return `"${mermaidInner(text)}"`;
}

/** What goes between the quotes. */
function mermaidInner(text: string): string {
  return text.replace(/[^A-Za-z0-9 _.\-]/gu, (ch) => `#${ch.codePointAt(0)};`);
}

/**
 * Convert a graph to Mermaid flowchart format.
 *
 * Works with both `Graph` and `LabeledDirectedGraph`. For labeled graphs,
 * edge labels are included using Mermaid's `-->|label|` syntax.
 *
 * @param graph - The graph to convert
 * @param options - Mermaid rendering options
 * @returns A string containing valid Mermaid source code
 *
 * @example
 * ```typescript
 * const g = new Graph();
 * g.addEdge("A", "B");
 * console.log(toMermaid(g));
 * // graph LR
 * //     n0["A"]
 * //     n1["B"]
 * //     n0 --> n1
 * ```
 */
export function toMermaid(
  graph: Graph | LabeledDirectedGraph,
  options?: MermaidOptions
): string {
  const snap = readGraph(graph);
  const o = readFields(options, ["direction", "initial", "maxOutputBytes"], () => new InvalidOptionError());
  const direction = o?.direction ?? "LR";
  const initial = o?.initial;

  if (direction !== "LR" && direction !== "TD") throw new InvalidOptionError();
  const max = budgetOf(o?.maxOutputBytes as number | undefined);

  const nodes = snap.nodes; // canonical order
  const ids = new Map(nodes.map((node, index) => [node, `n${index}`]));
  const start = initial === undefined ? undefined : ids.get(initial as string);
  if (initial !== undefined && start === undefined) throw new NodeNotFoundError();

  const lines = new Lines(max);
  lines.push(`graph ${direction}`);

  // If there's an initial state, add a start marker.
  // We use Mermaid's circle syntax (( )) for the invisible start node.
  if (start !== undefined) lines.push(`    start(( )) --> ${start}`);

  for (const node of nodes) {
    lines.push(`    ${ids.get(node)}[${mermaidQuote(node)}]`);
  }

  for (const [from, to, labels] of arrows(snap)) {
    // ", " is written "#44; " inside a Mermaid label.
    const text = labels === undefined
      ? ""
      : `|"${escapeWithin(labels, "#44; ", (label) => mermaidInner(labelText(label)), lines.room())}"|`;
    lines.push(`    ${ids.get(from)} -->${text} ${ids.get(to)}`);
  }

  return lines.join();
}

// ===========================================================================
// toAsciiTable -- Plain text table
// ===========================================================================
//
// For labeled graphs, we produce a transition table — the kind you'd see
// in a textbook when describing a finite state machine:
//
//   State      | coin      | push
//   -----------+-----------+----------
//   locked     | unlocked  | locked
//   unlocked   | unlocked  | locked
//
// Each row is a state (node), each column is a label (input symbol), and
// each cell is the destination state. If a transition doesn't exist, the
// cell shows "-" (a dash).
//
// If a state has multiple destinations for the same label (which shouldn't
// happen in a DFA but can happen in our general labeled graph), we join
// them with ", ".
//
// For unlabeled graphs, we produce a simpler adjacency list:
//
//   Node    | Successors
//   --------+-----------
//   A       | B, C
//   B       | D
//   C       | D
//   D       | -
//
// The table's own punctuation is the newline (next row), `|` (next column),
// `,` (next item in a cell) and a lone `-` (empty cell). A name containing
// one of them could otherwise forge rows, columns or destinations, so:
//
//   in a name or label      written as
//   \  |  ,                 \\  \|  \,
//   newline                 \n   (other control characters likewise)
//   a name that is just -   \-

/** Escape one name or label for use in a table cell. */
function tableCell(text: string): string {
  let cell = escapeControls(text.replace(/[\\|,]/g, "\\$&"));
  // "-" is the empty-cell marker and "---" the separator row, so a cell that
  // starts with "-" gets a backslash. Padding adds spaces, so a space at
  // either end of a name would vanish into it ("pay " would read as "pay"):
  // those are written \u0020.
  if (cell.startsWith("-")) cell = `\\${cell}`;
  // Counted with plain loops: the regular expression / +$/ backtracks
  // quadratically on a long run of spaces followed by anything else.
  let start = 0;
  while (start < cell.length && cell.charCodeAt(start) === 0x20) start += 1;
  let end = cell.length;
  while (end > start && cell.charCodeAt(end - 1) === 0x20) end -= 1;
  let middle = cell.slice(start, end);
  // A combining mark right after the leading escape would attach to its
  // last "0": escape it like any mark after an escape.
  if (start > 0 && middle.length > 0) {
    const first = String.fromCodePoint(middle.codePointAt(0) as number);
    if (MARK.test(first)) middle = escapeOne(first) + middle.slice(first.length);
  }
  return "\\u0020".repeat(start) + middle + "\\u0020".repeat(cell.length - end);
}

/**
 * Column widths count CODE POINTS (section 7), not UTF-16 units: "é" is one
 * column whether it is written in one unit or not, and "😀" is one column,
 * not two. Names are well-formed, so every surrogate here is half of a pair.
 */
function width(text: string): number {
  let n = 0;
  for (let i = 0; i < text.length; i++) {
    const unit = text.charCodeAt(i);
    if (unit < 0xdc00 || unit > 0xdfff) n += 1; // a low surrogate ends a pair
  }
  return n;
}

/** `text` padded with spaces to `columns` code points. */
function pad(text: string, columns: number): string {
  return text + " ".repeat(columns - width(text));
}

/** How many bytes longer `text` is in UTF-8 than its width: 1 for a two-byte
 * character, 2 for a three-byte one, 3 for a four-byte one. */
function extraUtf8Bytes(text: string): number {
  return utf8Length(text) - width(text);
}

/**
 * One row: the node name, then for each non-empty column the items in it.
 * Columns are numbered from 1; an absent column is an empty cell. Storing only
 * the non-empty cells keeps a row's cost proportional to its edges, however
 * many columns the table has.
 */
interface Row {
  name: string;
  cells: Map<number, string[]>;
}

/**
 * Lay out a table.
 *
 * The size is computed from the headers, the names and the non-empty cells
 * alone, and checked against the limit BEFORE any line is built. The sum so
 * far only ever grows, so it is a lower bound of the final size, and we stop
 * as soon as it passes the limit.
 *
 * A popular destination appears in many cells as the same string, so its
 * UTF-8 excess is measured once and remembered. Measuring it at every
 * appearance would cost (name length x in-degree) before the limit could
 * refuse anything (CWE-407). Widths are found with a plain loop: `Math.max(...values)` passes every value as a
 * function argument, and a few hundred thousand of them overflow the stack.
 */
function layOutTable(
  headers: string[],
  rows: Row[],
  maxBytes: number,
  meter: (units: number) => void,
): string {
  // Each distinct string is measured ONCE -- its width and its UTF-8 excess
  // -- and remembered. A popular destination appears in many cells as the
  // same string; measuring it at every appearance would cost
  // (name length x in-degree) before the limit could refuse anything.
  const sized = new Map<string, { columns: number; extra: number }>();
  const size = (text: string): { columns: number; extra: number } => {
    let known = sized.get(text);
    if (known === undefined) {
      meter(text.length);
      known = { columns: width(text), extra: extraUtf8Bytes(text) };
      sized.set(text, known);
    }
    return known;
  };
  const widths = headers.map((header) => size(header).columns);
  // Every column after the first can show "-", which is one character.
  if (rows.length > 0) {
    for (let i = 1; i < widths.length; i++) widths[i] = Math.max(widths[i], 1);
  }

  const excess = (text: string): number => size(text).extra;

  // header + separator + rows, every line the same length plus its newline
  // (the last line has none), plus what UTF-8 needs beyond `.length`.
  let lineLength = 3 * (widths.length - 1); // the " | " separators
  for (const width of widths) lineLength += width;
  let extra = 0;
  const checkSize = (): void => {
    if ((rows.length + 2) * (lineLength + 1) - 1 + extra > maxBytes) {
      throw new OutputLimitExceededError();
    }
  };
  const widen = (column: number, width: number): void => {
    if (width > widths[column]) {
      lineLength += width - widths[column];
      widths[column] = width;
    }
  };

  for (const header of headers) extra += excess(header);
  checkSize();
  for (const row of rows) {
    widen(0, size(row.name).columns);
    extra += excess(row.name);
    checkSize();
    for (const [column, items] of row.cells) {
      let cell = -2; // there is one ", " fewer than there are items
      for (const item of items) {
        cell += 2 + size(item).columns;
        extra += excess(item);
        widen(column, cell);
        checkSize();
      }
    }
  }

  const lines: string[] = [];
  lines.push(headers.map((header, i) => pad(header, widths[i])).join(" | "));
  lines.push(widths.map((width) => "-".repeat(width)).join("-+-"));
  for (const row of rows) {
    const parts = [pad(row.name, widths[0])];
    for (let i = 1; i < widths.length; i++) {
      parts.push(pad(row.cells.get(i)?.join(", ") ?? "-", widths[i]));
    }
    lines.push(parts.join(" | "));
  }
  return lines.join("\n");
}

/**
 * Convert a graph to an ASCII table string.
 *
 * For `LabeledDirectedGraph`: produces a transition table where rows are
 * nodes, columns are unique labels, and cells are destination nodes.
 *
 * For `Graph`: produces an adjacency list where rows are nodes and
 * the second column lists all successors.
 *
 * @param graph - The graph to convert
 * @param options - Output size limit
 * @returns A formatted ASCII table string
 *
 * @example
 * ```typescript
 * const g = new Graph();
 * g.addEdge("A", "B");
 * g.addEdge("A", "C");
 * console.log(toAsciiTable(g));
 * // Node | Successors
 * // -----+-----------
 * // A    | B, C
 * // B    | -
 * // C    | -
 * ```
 */
export function toAsciiTable(
  graph: Graph | LabeledDirectedGraph,
  options?: AsciiTableOptions
): string {
  const snap = readGraph(graph);
  const o = readFields(options, ["maxOutputBytes", "meter"], () => new InvalidOptionError());
  const maxBytes = budgetOf(o?.maxOutputBytes as number | undefined);

  // One row per node, in sorted order. Each name is escaped once and the same
  // string is then shared by every cell that mentions it.
  const nodes = snap.nodes; // canonical order
  const shown = new Map(nodes.map((node) => [node, tableCell(node)]));
  const rows = new Map<string, Row>(
    nodes.map((node) => [node, { name: shown.get(node)!, cells: new Map() }])
  );

  /** Append `to` to the cell of `from` in `column`. */
  const put = (from: string, column: number, to: string): void => {
    const cells = rows.get(from)!.cells;
    const items = cells.get(column);
    if (items === undefined) cells.set(column, [shown.get(to)!]);
    else items.push(shown.get(to)!);
  };

  let headers: string[];
  if (snap.labeled) {
    // A transition table: one column per distinct label.
    const edges = snap.edges; // sorted, so each cell fills in order
    const labels = sortedText(new Set(edges.map(([, , label]) => label as string)));
    const column = new Map(labels.map((label, i) => [label, i + 1]));
    for (const [from, to, label] of edges) {
      put(from, column.get(label as string)!, to);
    }
    headers = ["State", ...labels.map(tableCell)];
  } else {
    // An adjacency list: a single column of successors.
    for (const [from, to] of arrows(snap)) {
      put(from, 1, to);
    }
    headers = ["Node", "Successors"];
  }

  // The meter hears the total once, after the layout (see `metered` in
  // graph.ts): called mid-layout, the caller's code could change the graph.
  const meter = safeMeter(o?.meter);
  let units = 0;
  try {
    return layOutTable(headers, [...rows.values()], maxBytes, (n) => {
      units += n;
    });
  } finally {
    meter(units);
  }
}
