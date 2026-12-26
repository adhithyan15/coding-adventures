/**
 * errors.ts -- the fourteen ways an operation can refuse
 * ======================================================
 *
 * The contract (`code/specs/contracts/directed-graph/directed-graph.warrant`,
 * section 5) names every way a graph operation can fail, and gives each a
 * stable code:
 *
 *     DG-001 INVALID_LIMIT            DG-008 NODE_NOT_FOUND
 *     DG-002 INVALID_NAME             DG-009 EDGE_NOT_FOUND
 *     DG-003 INVALID_LABEL            DG-010 CYCLE
 *     DG-004 INVALID_WEIGHT           DG-011 NODE_LIMIT_EXCEEDED
 *     DG-005 INVALID_PROPERTY         DG-012 EDGE_LIMIT_EXCEEDED
 *     DG-006 INVALID_OPTION           DG-013 PROPERTY_LIMIT_EXCEEDED
 *     DG-007 SELF_LOOP                DG-014 OUTPUT_LIMIT_EXCEEDED
 *
 * Each code has one class here, all extending `DirectedGraphError`, so a
 * caller can write either `catch (e) { if (e instanceof CycleError) .. }` or
 * `if (e instanceof DirectedGraphError && e.code === "DG-010")`.
 *
 * An error is a BARE CASE. It carries no node name, label, path or count, and
 * its message is fixed text (CWE-209: an error message must not echo input).
 * Why does that matter for a graph? Node names come from whoever built the
 * graph -- package names, file paths, user-typed state names. If an error
 * quoted them, a log line or an HTTP error page would repeat attacker-chosen
 * text, including line breaks that forge new log lines (CWE-117). A caller
 * that needs the offending cycle asks `Graph.findCycle()`, which returns it
 * as data.
 */

/** The contract's error cases and their stable codes. */
export const GraphErrorCode = Object.freeze({
  INVALID_LIMIT: "DG-001",
  INVALID_NAME: "DG-002",
  INVALID_LABEL: "DG-003",
  INVALID_WEIGHT: "DG-004",
  INVALID_PROPERTY: "DG-005",
  INVALID_OPTION: "DG-006",
  SELF_LOOP: "DG-007",
  NODE_NOT_FOUND: "DG-008",
  EDGE_NOT_FOUND: "DG-009",
  CYCLE: "DG-010",
  NODE_LIMIT_EXCEEDED: "DG-011",
  EDGE_LIMIT_EXCEEDED: "DG-012",
  PROPERTY_LIMIT_EXCEEDED: "DG-013",
  OUTPUT_LIMIT_EXCEEDED: "DG-014",
} as const);

/** The name of a case, such as `"CYCLE"`. */
export type GraphErrorName = keyof typeof GraphErrorCode;
/** The stable code of a case, such as `"DG-010"`. */
export type GraphErrorCode = (typeof GraphErrorCode)[GraphErrorName];

/** The fixed message of each case. No message contains caller input. */
const MESSAGES: Readonly<Record<GraphErrorName, string>> = Object.freeze({
  INVALID_LIMIT: "a graph limit is above its hard maximum, or a name or label limit is zero",
  INVALID_NAME: "a node name is empty, too long, not well-formed text, or holds a control character",
  INVALID_LABEL: "an edge label is empty, too long, not well-formed text, or holds a control character",
  INVALID_WEIGHT: "an edge weight must be a finite number",
  INVALID_PROPERTY: "a property key or value is not allowed",
  INVALID_OPTION: "a render option is outside its allowed set",
  SELF_LOOP: "self-loops are not allowed in this graph",
  NODE_NOT_FOUND: "the node is not in the graph",
  EDGE_NOT_FOUND: "the edge is not in the graph",
  CYCLE: "the graph has a cycle, so it has no topological order",
  NODE_LIMIT_EXCEEDED: "the graph would hold more nodes than its limit",
  EDGE_LIMIT_EXCEEDED: "the graph would hold more edges than its limit",
  PROPERTY_LIMIT_EXCEEDED: "the graph would hold more properties than its limit",
  OUTPUT_LIMIT_EXCEEDED: "the rendering would be larger than its byte budget",
});

/** Every refusal of this package. `code` is the contract's stable code and
 * `codeName` its case name. */
export class DirectedGraphError extends Error {
  readonly code: GraphErrorCode;
  readonly codeName: GraphErrorName;

  constructor(codeName: GraphErrorName) {
    // An own key only: `new DirectedGraphError("constructor")` used to find
    // Object's constructor on the prototype chain and use it as the code.
    if (typeof codeName !== "string" || !Object.hasOwn(MESSAGES, codeName)) {
      throw new TypeError("not a directed-graph error case");
    }
    super(MESSAGES[codeName]);
    this.code = GraphErrorCode[codeName];
    this.codeName = codeName;
    this.name = new.target.name;
  }
}

// One class per case. Each takes no arguments: there is nothing to carry.

export class InvalidLimitError extends DirectedGraphError {
  constructor() { super("INVALID_LIMIT"); }
}
export class InvalidNameError extends DirectedGraphError {
  constructor() { super("INVALID_NAME"); }
}
export class InvalidLabelError extends DirectedGraphError {
  constructor() { super("INVALID_LABEL"); }
}
export class InvalidWeightError extends DirectedGraphError {
  constructor() { super("INVALID_WEIGHT"); }
}
export class InvalidPropertyError extends DirectedGraphError {
  constructor() { super("INVALID_PROPERTY"); }
}
export class InvalidOptionError extends DirectedGraphError {
  constructor() { super("INVALID_OPTION"); }
}
export class SelfLoopError extends DirectedGraphError {
  constructor() { super("SELF_LOOP"); }
}
export class NodeNotFoundError extends DirectedGraphError {
  constructor() { super("NODE_NOT_FOUND"); }
}
export class EdgeNotFoundError extends DirectedGraphError {
  constructor() { super("EDGE_NOT_FOUND"); }
}
export class CycleError extends DirectedGraphError {
  constructor() { super("CYCLE"); }
}
export class NodeLimitExceededError extends DirectedGraphError {
  constructor() { super("NODE_LIMIT_EXCEEDED"); }
}
export class EdgeLimitExceededError extends DirectedGraphError {
  constructor() { super("EDGE_LIMIT_EXCEEDED"); }
}
export class PropertyLimitExceededError extends DirectedGraphError {
  constructor() { super("PROPERTY_LIMIT_EXCEEDED"); }
}
export class OutputLimitExceededError extends DirectedGraphError {
  constructor() { super("OUTPUT_LIMIT_EXCEEDED"); }
}

// CI-S16 R5: the owner freezes what it exports, so no caller can replace a
// method on these classes for everyone else.
for (const cls of [
  DirectedGraphError, InvalidLimitError, InvalidNameError, InvalidLabelError,
  InvalidWeightError, InvalidPropertyError, InvalidOptionError, SelfLoopError,
  NodeNotFoundError, EdgeNotFoundError, CycleError, NodeLimitExceededError,
  EdgeLimitExceededError, PropertyLimitExceededError, OutputLimitExceededError,
]) {
  Object.freeze(cls.prototype);
  Object.freeze(cls);
}
