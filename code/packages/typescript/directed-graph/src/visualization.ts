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

import { Graph, NodeNotFoundError } from "./graph.js";
import { LabeledDirectedGraph } from "./labeled-graph.js";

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
  /** Refuse an encoded diagram larger than this many UTF-8 bytes. */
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
  /** Refuse an encoded diagram larger than this many UTF-8 bytes. */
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
}

const DEFAULT_MAX_OUTPUT_BYTES = 16 * 1024 * 1024;
const HARD_MAX_OUTPUT_BYTES = 256 * 1024 * 1024;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------
// Their messages are fixed text: an error must not echo a caller's input back
// into a log or a response (CWE-209).

/** Thrown when a render option is outside the values it may take. */
export class InvalidOptionError extends Error {
  constructor() {
    super("Invalid render option");
    this.name = "InvalidOptionError";
  }
}

/** Thrown when a rendering would be larger than `maxOutputBytes`. */
export class OutputLimitExceededError extends Error {
  constructor() {
    super("Output limit exceeded");
    this.name = "OutputLimitExceededError";
  }
}

/** The error for an `initial` option that names no node; fixed message. */
function unknownInitial(initial: string): NodeNotFoundError {
  return new NodeNotFoundError(initial, "Initial node not found");
}

// ---------------------------------------------------------------------------
// Helper: the edges a diagram draws
// ---------------------------------------------------------------------------
//
// DOT and Mermaid draw one arrow per (from, to) pair. For a labeled graph the
// arrow carries all the labels of that pair, joined with ", ".

/** One arrow and its labels in display order. */
type Arrow = readonly [from: string, to: string, labels: readonly string[] | undefined];

/** Order two strings by code unit, the order the rest of the package uses. */
function compare(a: string, b: string): number {
  return a < b ? -1 : a > b ? 1 : 0;
}

/**
 * The arrows of a graph, sorted by (from, to) so that the output does not
 * depend on the order in which edges were added.
 */
function arrows(graph: Graph | LabeledDirectedGraph): Arrow[] {
  if (!(graph instanceof LabeledDirectedGraph)) {
    return graph
      .edges()
      .sort((a, b) => compare(a[0], b[0]) || compare(a[1], b[1]))
      .map(([from, to]) => [from, to, undefined]);
  }

  // `edges()` is sorted by (from, to, label), so the labels of one pair are
  // next to each other. We compare both names rather than a joined key, which
  // two different pairs could share (CWE-1289).
  const grouped: { from: string; to: string; labels: string[] }[] = [];
  for (const [from, to, label] of graph.edges()) {
    const last = grouped[grouped.length - 1];
    if (last !== undefined && last.from === from && last.to === to) {
      last.labels.push(label);
    } else {
      grouped.push({ from, to, labels: [label] });
    }
  }
  return grouped.map(({ from, to, labels }) => [from, to,
    labels.length === 1 && labels[0] === "" ? undefined : labels]);
}

// ---------------------------------------------------------------------------
// Helper: control characters
// ---------------------------------------------------------------------------
//
// A newline inside a name would start a new line of output. All C0 and C1
// controls, and Unicode's two line separators, are written as visible escapes.
// So are the characters that are invisible or reorder the text around them --
// zero-width characters (U+200B-U+200F, U+FEFF) and the bidirectional
// embeddings, overrides and isolates (U+202A-U+202E, U+2066-U+2069) -- which
// could otherwise make a diagram or table read differently from what it says.
// Callers must already have doubled any backslash, so that a real newline
// (`\n`) cannot be confused with a backslash followed by "n" (`\\n`).

const CONTROL_CHARACTERS =
  /[\u0000-\u001f\u007f-\u009f\u200b-\u200f\u2028-\u202e\u2066-\u2069\ufeff]/g;

function escapeControls(text: string): string {
  return text.replace(CONTROL_CHARACTERS, (ch) => {
    if (ch === "\n") return "\\n";
    if (ch === "\r") return "\\r";
    return `\\u${ch.charCodeAt(0).toString(16).padStart(4, "0")}`;
  });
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

function dotEscape(text: string): string {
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
type DotAttr = readonly [key: string, value: string];

function readDotAttrs(attrs: Record<string, string>): DotAttr[] {
  return Object.keys(attrs).sort().map((key) => {
    if (!DOT_ATTRIBUTES.has(key)) throw new InvalidOptionError();
    const value = attrs[key];
    if (typeof value !== "string") throw new InvalidOptionError();
    return [key, value];
  });
}

function writeDotAttrs(attrs: readonly DotAttr[], write: DiagramWriter): void {
  write(" [");
  for (const [index, [key, value]] of attrs.entries()) {
    if (index !== 0) write(", ");
    write(key, "=");
    writeQuoted(value, dotEscape, write);
  }
  write("]");
}

type DiagramWriter = (...chunks: string[]) => void;

/** Escape bounded tokens so a single long value cannot allocate its full
 * escaped form before measurement. Keep UTF-16 surrogate pairs together. */
function writeEscaped(text: string, escape: (input: string) => string, write: DiagramWriter): void {
  for (let start = 0; start < text.length;) {
    let end = Math.min(start + 1024, text.length);
    const last = text.charCodeAt(end - 1);
    const next = text.charCodeAt(end);
    if (last >= 0xd800 && last <= 0xdbff && next >= 0xdc00 && next <= 0xdfff) end++;
    write(escape(text.slice(start, end)));
    start = end;
  }
}

function writeQuoted(text: string, escape: (input: string) => string, write: DiagramWriter): void {
  write('"');
  writeEscaped(text, escape, write);
  write('"');
}

function diagramBudget(maxBytes: number | undefined): number | undefined {
  if (maxBytes !== undefined &&
      (!Number.isSafeInteger(maxBytes) || maxBytes < 0 || maxBytes > HARD_MAX_OUTPUT_BYTES)) {
    throw new InvalidOptionError();
  }
  return maxBytes;
}

/** Measure escaped chunks before collecting output. Check each chunk again
 * during collection so a changed input cannot exceed the measured budget. */
function renderDiagram(maxBytes: number | undefined, render: (write: DiagramWriter) => void): string {
  const parts: string[] = [];
  if (maxBytes === undefined) {
    render((...chunks) => { parts.push(...chunks); });
  } else {
    let remaining = maxBytes;
    const measure: DiagramWriter = (...chunks) => {
      for (const chunk of chunks) {
        remaining -= chunk.length + extraUtf8Bytes(chunk);
        if (remaining < 0) throw new OutputLimitExceededError();
      }
    };
    render(measure);
    remaining = maxBytes;
    render((...chunks) => {
      measure(...chunks);
      parts.push(...chunks);
    });
  }
  return parts.join("");
}

function writeLabels(labels: readonly string[], escape: (text: string) => string, write: DiagramWriter): void {
  const separator = escape(", ");
  for (const [index, label] of labels.entries()) {
    if (index !== 0) write(separator);
    writeEscaped(label, escape, write);
  }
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
  // Apply defaults.
  const name = options?.name ?? "G";
  const rankdir = options?.rankdir ?? "LR";
  const nodeAttrs = options?.nodeAttrs ?? new Map();
  const initial = options?.initial;
  const maxBytes = diagramBudget(options?.maxOutputBytes);

  // `rankdir` is written bare. Accept only its two declared directions.
  if (typeof name !== "string" || (rankdir !== "LR" && rankdir !== "TB")) {
    throw new InvalidOptionError();
  }
  const nodes = graph.nodes().sort();
  const readNodeAttrs = (node: string): DotAttr[] | undefined => {
    const attrs = nodeAttrs.get(node);
    return attrs === undefined ? undefined : readDotAttrs(attrs);
  };
  const measuredAttrs = maxBytes === undefined ? undefined : new Map<string, DotAttr[]>();
  if (measuredAttrs !== undefined) {
    for (const node of nodes) {
      const attrs = readNodeAttrs(node);
      if (attrs !== undefined) measuredAttrs.set(node, attrs);
    }
  }

  // The start marker is the node "". A real node of that name would be the
  // same DOT node: its edges would look like initial arrows and its
  // attributes would restyle the marker. And `initial` must name a node, or
  // the arrow would silently create one.
  if (initial !== undefined) {
    if (graph.hasNode("")) {
      throw new InvalidOptionError();
    }
    if (!graph.hasNode(initial)) {
      throw unknownInitial(initial);
    }
  }

  const edges = arrows(graph);
  return renderDiagram(maxBytes, (write) => {
    write("digraph ");
    writeQuoted(name, dotEscape, write);
    write(" {\n", `    rankdir=${rankdir};\n`);
    if (initial !== undefined) {
      write('    "" [shape="none"];\n', '    "" -> ');
      writeQuoted(initial, dotEscape, write);
      write(";\n");
    }
    for (const node of nodes) {
      write("    ");
      writeQuoted(node, dotEscape, write);
      const attrs = measuredAttrs === undefined ? readNodeAttrs(node) : measuredAttrs.get(node);
      if (attrs !== undefined) writeDotAttrs(attrs, write);
      write(";\n");
    }
    for (const [from, to, labels] of edges) {
      write("    ");
      writeQuoted(from, dotEscape, write);
      write(" -> ");
      writeQuoted(to, dotEscape, write);
      if (labels !== undefined) {
        write(' [label="');
        writeLabels(labels, dotEscape, write);
        write('"]');
      }
      write(";\n");
    }
    write("}");
  });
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

function mermaidEscape(text: string): string {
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
  const direction = options?.direction ?? "LR";
  const initial = options?.initial;
  const maxBytes = diagramBudget(options?.maxOutputBytes);

  if (direction !== "LR" && direction !== "TD") {
    throw new InvalidOptionError();
  }

  const nodes = graph.nodes().sort();
  const ids = new Map(nodes.map((node, index) => [node, `n${index}`]));

  const initialId = initial === undefined ? undefined : ids.get(initial);
  if (initial !== undefined && initialId === undefined) throw unknownInitial(initial);
  const edges = arrows(graph);
  return renderDiagram(maxBytes, (write) => {
    write(`graph ${direction}`);
    if (initialId !== undefined) write(`\n    start(( )) --> ${initialId}`);
    for (const node of nodes) {
      write(`\n    ${ids.get(node)}[`);
      writeQuoted(node, mermaidEscape, write);
      write("]");
    }
    for (const [from, to, labels] of edges) {
      write(`\n    ${ids.get(from)} -->`);
      if (labels !== undefined) {
        write('|"');
        writeLabels(labels, mermaidEscape, write);
        write('"|');
      }
      write(` ${ids.get(to)}`);
    }
  });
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
  if (text === "-") return "\\-";
  return escapeControls(text.replace(/[\\|,]/g, "\\$&"));
}

/** How many bytes longer `text` is in UTF-8 than its `.length`. */
function extraUtf8Bytes(text: string): number {
  let extra = 0;
  for (const ch of text) {
    const code = ch.codePointAt(0)!;
    // UTF-8 takes 1, 2, 3 or 4 bytes; `.length` is 1 for the basic plane and
    // 2 above it. So the excess is 1 for two-byte characters and 2 for the rest.
    if (code > 0x7ff) extra += 2;
    else if (code > 0x7f) extra += 1;
  }
  return extra;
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
function layOutTable(headers: string[], rows: Row[], maxBytes: number): string {
  const widths = headers.map((header) => header.length);
  // Every column after the first can show "-", which is one character.
  if (rows.length > 0) {
    for (let i = 1; i < widths.length; i++) widths[i] = Math.max(widths[i], 1);
  }

  const measured = new Map<string, number>();
  const excess = (text: string): number => {
    let bytes = measured.get(text);
    if (bytes === undefined) {
      bytes = extraUtf8Bytes(text);
      measured.set(text, bytes);
    }
    return bytes;
  };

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
    widen(0, row.name.length);
    extra += excess(row.name);
    checkSize();
    for (const [column, items] of row.cells) {
      let width = -2; // there is one ", " fewer than there are items
      for (const item of items) {
        width += 2 + item.length;
        extra += excess(item);
        widen(column, width);
        checkSize();
      }
    }
  }

  const lines: string[] = [];
  lines.push(headers.map((header, i) => header.padEnd(widths[i])).join(" | "));
  lines.push(widths.map((width) => "-".repeat(width)).join("-+-"));
  for (const row of rows) {
    const parts = [row.name.padEnd(widths[0])];
    for (let i = 1; i < widths.length; i++) {
      parts.push((row.cells.get(i)?.join(", ") ?? "-").padEnd(widths[i]));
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
  const maxBytes = options?.maxOutputBytes ?? DEFAULT_MAX_OUTPUT_BYTES;
  // `!(a && b)` form, so that NaN is refused rather than let through.
  if (!(maxBytes >= 0 && maxBytes <= HARD_MAX_OUTPUT_BYTES)) {
    throw new InvalidOptionError();
  }

  // One row per node, in sorted order. Each name is escaped once and the same
  // string is then shared by every cell that mentions it.
  const nodes = graph.nodes().sort();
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
  if (graph instanceof LabeledDirectedGraph) {
    // A transition table: one column per distinct label.
    const edges = graph.edges(); // sorted, so each cell fills in order
    const labels = [...new Set(edges.map(([, , label]) => label))].sort();
    const column = new Map(labels.map((label, i) => [label, i + 1]));
    for (const [from, to, label] of edges) {
      put(from, column.get(label)!, to);
    }
    headers = ["State", ...labels.map(tableCell)];
  } else {
    // An adjacency list: a single column of successors.
    for (const [from, to] of arrows(graph)) {
      put(from, 1, to);
    }
    headers = ["Node", "Successors"];
  }

  return layOutTable(headers, [...rows.values()], maxBytes);
}
