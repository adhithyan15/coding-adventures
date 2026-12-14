/**
 * envelope.ts — read and validate an MD04 envelope, produce a TS `GraphDiagram`.
 *
 * The Rust bridge (`mermaid-to-diagram-ir`, MD04) prints one JSON object per
 * run.  This module is the *consumer's* half of that contract: it never trusts
 * the producer.  MD04 itself says "the consumer validates `schema_version`, then
 * validates the document again against the TS types and bounds before layout".
 *
 * Nothing here touches the host.  The envelope arrives as a string; the result
 * is a value or a typed failure.  There are no exceptions on bad input: every
 * path returns {@link Rejected} so a page build can turn it into a fallback.
 */

import type { DiagramDirection, DiagramShape, DiagramStyle, GraphDiagram, GraphEdge, GraphNode } from "@coding-adventures/diagram-ir";

/** Why a diagram could not become an image (MD05 §3.7). */
export type FallbackReason =
  | "no_ir"
  | "unsupported_family"
  | "parse_error"
  | "unsupported_syntax"
  | "bound_exceeded"
  | "invalid_envelope"
  | "invalid_svg"
  | "invalid_accessibility";

/** A structural limit; each is checked *before* the work it protects. */
export interface Bounds {
  readonly maxEnvelopeBytes: number;
  readonly maxNodes: number;
  readonly maxEdges: number;
  readonly maxLabelChars: number;
  readonly maxIdBytes: number;
  readonly maxDimension: number;
  readonly maxSvgBytes: number;
  readonly maxInstructions: number;
}

export const DEFAULT_BOUNDS: Bounds = {
  maxEnvelopeBytes: 1_048_576,
  maxNodes: 200,
  maxEdges: 400,
  maxLabelChars: 200,
  maxIdBytes: 128,
  maxDimension: 4096,
  maxSvgBytes: 262_144,
  maxInstructions: 5000,
};

/** A failed step: the reason is machine-readable, the message is for humans. */
export interface Rejected {
  readonly ok: false;
  readonly reason: FallbackReason;
  readonly message: string;
}

/** A diagram that passed every check, with the facts the caller needs. */
export interface Accepted {
  readonly ok: true;
  readonly family: "flowchart" | "state";
  readonly diagram: GraphDiagram;
  /** SHA-256 of the exact source bytes, as the bridge recorded it. */
  readonly sourceSha256: string | null;
  readonly bridgeVersion: string;
  readonly parserVersion: string;
}

const DIRECTIONS: ReadonlySet<string> = new Set(["tb", "bt", "lr", "rl"]);
const SHAPES: ReadonlySet<string> = new Set(["rect", "rounded_rect", "ellipse", "diamond"]);
const HEX64 = /^[0-9a-f]{64}$/;
const COLOR = /^(#[0-9a-fA-F]{3,8}|[A-Za-z]{1,32})$/;

function reject(reason: FallbackReason, message: string): Rejected {
  return { ok: false, reason, message };
}

type Json = Record<string, unknown>;

function isObject(value: unknown): value is Json {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

/** Count UTF-8 bytes without needing a host encoder. */
function utf8Length(text: string): number {
  let bytes = 0;
  for (const ch of text) {
    const cp = ch.codePointAt(0)!;
    bytes += cp < 0x80 ? 1 : cp < 0x800 ? 2 : cp < 0x10000 ? 3 : 4;
  }
  return bytes;
}

/**
 * Parse and validate an envelope.  Success means: the status was `ok`, the
 * diagram is a well-formed graph within `bounds`, ids are unique, and every
 * edge endpoint names a node.
 */
export function readEnvelope(text: string, bounds: Bounds = DEFAULT_BOUNDS): Accepted | Rejected {
  if (utf8Length(text) > bounds.maxEnvelopeBytes) {
    return reject("bound_exceeded", `envelope is larger than ${bounds.maxEnvelopeBytes} bytes`);
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    return reject("invalid_envelope", "envelope is not valid JSON");
  }
  if (!isObject(parsed)) return reject("invalid_envelope", "envelope is not a JSON object");
  if (parsed.schema_version !== 1) {
    return reject("invalid_envelope", `unknown schema_version ${JSON.stringify(parsed.schema_version)}`);
  }

  const status = parsed.status;
  if (status === "unsupported") {
    const family = typeof parsed.family === "string" ? parsed.family : "unknown";
    return reject("unsupported_family", `the ${boundedText(family)} diagram family is not supported yet`);
  }
  if (status === "error") return rejectedByBridge(parsed.error);
  if (status !== "ok") return reject("invalid_envelope", "envelope status is not ok, unsupported or error");

  const family = parsed.family;
  if (family !== "flowchart" && family !== "state") {
    return reject("invalid_envelope", "ok envelope has an unknown family");
  }
  const bridge = isObject(parsed.bridge) && typeof parsed.bridge.version === "string" ? parsed.bridge.version : "";
  const parser = isObject(parsed.parser) && typeof parsed.parser.version === "string" ? parsed.parser.version : "";
  const source = isObject(parsed.source) && typeof parsed.source.sha256 === "string" && HEX64.test(parsed.source.sha256)
    ? parsed.source.sha256 : null;

  const built = buildDiagram(parsed.diagram, bounds);
  if (!built.ok) return built;
  return { ok: true, family, diagram: built.diagram, sourceSha256: source, bridgeVersion: bridge, parserVersion: parser };
}

/** Keep a message short and free of control characters before it is shown. */
function boundedText(text: string): string {
  return text.replace(/[\u0000-\u001f\u007f-\u009f]/g, " ").slice(0, 200);
}

/** Map the bridge's own `error` object to a fallback. */
function rejectedByBridge(error: unknown): Rejected {
  if (!isObject(error) || typeof error.code !== "string") {
    return reject("invalid_envelope", "error envelope has no error code");
  }
  const message = typeof error.message === "string" ? boundedText(error.message) : "";
  const span = isObject(error.span) && typeof error.span.line === "number" && typeof error.span.column === "number"
    ? ` (line ${error.span.line}, column ${error.span.column})` : "";
  switch (error.code) {
    case "input_too_large":
    case "bound_exceeded":
      return reject("bound_exceeded", `the bridge refused the diagram: ${error.code}`);
    case "unsupported_syntax":
    case "unsupported_feature":
    case "parser_rejected":
      return reject("unsupported_syntax", `${message || error.code}${span}`);
    default:
      return reject("parse_error", `${message || error.code}${span}`);
  }
}

/** Validate the `diagram` member and convert it to the TS IR. */
function buildDiagram(value: unknown, bounds: Bounds): { ok: true; diagram: GraphDiagram } | Rejected {
  if (!isObject(value) || value.kind !== "graph") return reject("invalid_envelope", "diagram is not a graph");
  if (typeof value.direction !== "string" || !DIRECTIONS.has(value.direction)) {
    return reject("invalid_envelope", "diagram direction is invalid");
  }
  if (!Array.isArray(value.nodes) || !Array.isArray(value.edges)) {
    return reject("invalid_envelope", "diagram nodes and edges must be arrays");
  }
  if (value.nodes.length === 0) return reject("parse_error", "the diagram has no nodes to draw");
  if (value.nodes.length > bounds.maxNodes) return reject("bound_exceeded", `more than ${bounds.maxNodes} nodes`);
  if (value.edges.length > bounds.maxEdges) return reject("bound_exceeded", `more than ${bounds.maxEdges} edges`);
  if (Array.isArray(value.groups) && value.groups.length > 0) {
    return reject("unsupported_syntax", "subgraphs and composite states are not drawn yet");
  }

  const nodes: GraphNode[] = [];
  const ids = new Set<string>();
  for (const raw of value.nodes) {
    const node = buildNode(raw, bounds);
    if (!("id" in node)) return node;
    if (ids.has(node.id)) return reject("invalid_envelope", "duplicate node id");
    ids.add(node.id);
    nodes.push(node);
  }
  const edges: GraphEdge[] = [];
  for (const raw of value.edges) {
    const edge = buildEdge(raw, ids, bounds);
    if (!("from" in edge)) return edge;
    edges.push(edge);
  }

  const diagram: GraphDiagram = { kind: "graph", direction: value.direction as DiagramDirection, nodes, edges };
  if (typeof value.title === "string") {
    const title = checkedLabel(value.title, bounds);
    if (typeof title !== "string") return title;
    diagram.title = title;
  }
  if (value.accessibility !== undefined) {
    if (!isObject(value.accessibility)) return reject("invalid_envelope", "diagram accessibility metadata is invalid");
    const accessibility: NonNullable<GraphDiagram["accessibility"]> = {};
    for (const key of ["title", "description", "alt"] as const) {
      const raw = value.accessibility[key];
      if (raw === undefined) continue;
      if (typeof raw !== "string") return reject("invalid_envelope", `diagram accessibility ${key} is not text`);
      const checked = checkedLabel(raw, bounds);
      if (typeof checked !== "string") return checked;
      accessibility[key] = checked;
    }
    diagram.accessibility = accessibility;
  }
  return { ok: true, diagram };
}

/** A label is data: bounded in length and free of characters XML cannot hold. */
function checkedLabel(text: string, bounds: Bounds): string | Rejected {
  if ([...text].length > bounds.maxLabelChars) return reject("bound_exceeded", `a label is longer than ${bounds.maxLabelChars} characters`);
  // C0 controls other than TAB/LF/CR, and U+FFFE/U+FFFF, cannot appear in XML 1.0.
  if (/[\u0000-\u0008\u000b\u000c\u000e-\u001f￾￿]/.test(text)) return reject("invalid_envelope", "a label has a character XML cannot hold");
  return text;
}

function buildNode(raw: unknown, bounds: Bounds): GraphNode | Rejected {
  if (!isObject(raw) || typeof raw.id !== "string" || raw.id === "") return reject("invalid_envelope", "a node has no id");
  if (utf8Length(raw.id) > bounds.maxIdBytes) return reject("bound_exceeded", "a node id is too long");
  const labelObject = raw.label;
  const labelText = isObject(labelObject) && typeof labelObject.text === "string" ? labelObject.text : "";
  const label = checkedLabel(labelText, bounds);
  if (typeof label !== "string") return label;
  const node: GraphNode = { id: raw.id, label: { text: label } };
  if (raw.shape !== undefined) {
    if (typeof raw.shape !== "string" || !SHAPES.has(raw.shape)) return reject("invalid_envelope", "a node has an unknown shape");
    node.shape = raw.shape as DiagramShape;
  }
  if (raw.style !== undefined) {
    const style = checkedStyle(raw.style);
    if (!isStyle(style)) return style;
    node.style = style;
  }
  return node;
}

function buildEdge(raw: unknown, ids: ReadonlySet<string>, bounds: Bounds): GraphEdge | Rejected {
  if (!isObject(raw) || !isObject(raw.from) || !isObject(raw.to)) return reject("invalid_envelope", "an edge has no endpoints");
  const from = raw.from.node;
  const to = raw.to.node;
  if (typeof from !== "string" || typeof to !== "string") return reject("invalid_envelope", "an edge endpoint has no node");
  if (!ids.has(from) || !ids.has(to)) {
    return reject("unsupported_syntax", "an edge ends at something that is not a drawable node (a composite state?)");
  }
  if (raw.kind !== "directed" && raw.kind !== "undirected") return reject("invalid_envelope", "an edge has an unknown kind");
  const edge: GraphEdge = { from: { node: from }, to: { node: to }, kind: raw.kind };
  if (raw.label !== undefined) {
    const text = isObject(raw.label) && typeof raw.label.text === "string" ? raw.label.text : null;
    if (text === null) return reject("invalid_envelope", "an edge label has no text");
    const label = checkedLabel(text, bounds);
    if (typeof label !== "string") return label;
    if (label !== "") edge.label = { text: label };
  }
  if (raw.style !== undefined) {
    const style = checkedStyle(raw.style);
    if (!isStyle(style)) return style;
    edge.style = style;
  }
  return edge;
}

function isStyle(value: DiagramStyle | Rejected): value is DiagramStyle {
  return !("ok" in value);
}

/** Style values flow into SVG attributes, so they are allow-listed (MD04 "Strings"). */
function checkedStyle(raw: unknown): DiagramStyle | Rejected {
  if (!isObject(raw)) return reject("invalid_envelope", "style is not an object");
  const style: DiagramStyle = {};
  for (const key of ["fill", "stroke", "textColor"] as const) {
    const value = raw[key];
    if (value === undefined) continue;
    if (typeof value !== "string" || !COLOR.test(value)) return reject("invalid_envelope", `style ${key} is not a colour`);
    style[key] = value;
  }
  for (const key of ["strokeWidth", "fontSize", "cornerRadius"] as const) {
    const value = raw[key];
    if (value === undefined) continue;
    if (typeof value !== "number" || !Number.isFinite(value) || value < 0 || value > 10000) {
      return reject("invalid_envelope", `style ${key} is out of range`);
    }
    style[key] = value;
  }
  return style;
}
