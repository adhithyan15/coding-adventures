/**
 * Determinize ordered byte-pattern graphs and emit one-byte TypeScript
 * decisions. A later scanner owns source access and checkpoint accounting.
 */
import {
  compileByteTokenPattern,
  type ByteTokenOperation,
} from "./byte-token-pattern.js";
import type { TokenDefinition } from "./token-grammar.js";

const MAX_DEFINITIONS = 128;
const MAX_GRAPH_OPERATIONS = 8192;
const MAX_STATES = 1024;
const MAX_CONSTRUCTION_WORK = 4_194_304;
const BYTE_VALUES = 256;
const NO_MATCH = -1;

type Pattern = Pick<TokenDefinition, "pattern" | "isRegex">;
type Limit = "definitions" | "operations" | "states" | "work" | "replay";

export class ByteTokenMachineError extends Error {
  constructor(readonly kind: Limit) {
    super("Byte token machine rejected by the " + kind + " limit.");
    this.name = "ByteTokenMachineError";
  }
}

type GraphByte = Extract<ByteTokenOperation, { kind: "byte" }> & { readonly address: number };
type GraphOperation =
  | GraphByte
  | Extract<ByteTokenOperation, { kind: "split" }>
  | { readonly kind: "accept"; readonly definition: number };

interface CatalogueGraph {
  readonly operations: readonly GraphOperation[];
  readonly roots: readonly number[];
}

/** Rebase each graph into an internal address space in catalogue order. */
function joinPatterns(definitions: readonly Pattern[]): CatalogueGraph {
  if (definitions.length === 0 || definitions.length > MAX_DEFINITIONS) {
    throw new ByteTokenMachineError("definitions");
  }
  const operations: GraphOperation[] = [];
  const roots: number[] = [];
  for (const [definition, pattern] of definitions.entries()) {
    const program = compileByteTokenPattern(pattern);
    const base = operations.length;
    if (base + program.operations.length > MAX_GRAPH_OPERATIONS) {
      throw new ByteTokenMachineError("operations");
    }
    roots.push(base + program.entry);
    for (const operation of program.operations) {
      switch (operation.kind) {
        case "accept":
          operations.push({ kind: "accept", definition });
          break;
        case "byte":
          operations.push({ ...operation, next: base + operation.next, address: operations.length });
          break;
        case "split":
          operations.push({ kind: "split", first: base + operation.first, second: base + operation.second });
          break;
      }
    }
  }
  return { operations, roots };
}

interface OrderedClosure {
  readonly bytes: readonly GraphByte[];
  readonly accepted: number;
}

interface ByteTransition {
  readonly low: number;
  high: number;
  readonly target: number;
}

interface ClosedState extends OrderedClosure {
  readonly transitions: ByteTransition[];
}

class Determinizer {
  private readonly states: ClosedState[] = [];
  private readonly knownStates = new Map<string, number>();
  private work = 0;

  constructor(private readonly graph: CatalogueGraph) {}

  build(): readonly ClosedState[] {
    this.intern(this.close(this.graph.roots));
    // New states join the end of this list, yielding stable breadth-first
    // numbering. Adjacent byte values with the same successor share a case.
    for (let index = 0; index < this.states.length; index++) {
      const state = this.states[index];
      if (state.bytes.length === 0) continue;
      for (let byte = 0; byte < BYTE_VALUES; byte++) {
        const target = this.advance(state.bytes, byte);
        if (target === NO_MATCH) continue;
        const previous = state.transitions.at(-1);
        if (previous?.target === target && previous.high + 1 === byte) {
          previous.high = byte;
        } else {
          state.transitions.push({ low: byte, high: byte, target });
        }
      }
    }
    return this.states;
  }

  private charge(): void {
    if (this.work === MAX_CONSTRUCTION_WORK) throw new ByteTokenMachineError("work");
    this.work++;
  }

  /**
   * Follow split edges in order. Two paths at the same operation and byte
   * position have the same future, so the earlier path dominates. At the
   * first accept, only the byte paths already visited can still outrank it.
   */
  private close(roots: readonly number[]): OrderedClosure {
    const pending = [...roots].reverse();
    const seen = new Set<number>();
    const bytes: GraphByte[] = [];
    while (pending.length > 0) {
      this.charge();
      const index = pending.pop()!;
      if (seen.has(index)) continue;
      seen.add(index);
      const operation = this.graph.operations[index];
      switch (operation.kind) {
        case "accept":
          return { bytes, accepted: operation.definition };
        case "byte":
          bytes.push(operation);
          break;
        case "split":
          pending.push(operation.second, operation.first);
          break;
      }
    }
    return { bytes, accepted: NO_MATCH };
  }

  private intern(closure: OrderedClosure): number {
    const key = closure.accepted + ":" + closure.bytes.map((operation) => operation.address).join(",");
    const known = this.knownStates.get(key);
    if (known !== undefined) return known;
    const index = this.states.length;
    if (index === MAX_STATES) throw new ByteTokenMachineError("states");
    this.knownStates.set(key, index);
    this.states.push({ ...closure, transitions: [] });
    return index;
  }

  private advance(paths: readonly GraphByte[], byte: number): number {
    const next: number[] = [];
    for (const path of paths) {
      for (const [low, high] of path.ranges) {
        this.charge();
        if (byte < low) break;
        if (byte <= high) {
          next.push(path.next);
          break;
        }
      }
    }
    return next.length === 0 ? NO_MATCH : this.intern(this.close(next));
  }
}

/**
 * Only non-accepting states reachable after a checkpoint can be replayed.
 * A later accepting state resets the distance. A cycle in this subgraph
 * would let a failing token inspect arbitrarily far beyond its checkpoint.
 */
function maximumReplay(states: readonly ClosedState[]): number {
  const depths = new Int32Array(states.length);
  function depth(index: number): number {
    const state = states[index];
    if (state.accepted !== NO_MATCH) return 0;
    const cached = depths[index];
    if (cached === -1) throw new ByteTokenMachineError("replay");
    if (cached > 0) return cached;
    depths[index] = -1;
    let bound = 1;
    for (const { target } of state.transitions) {
      bound = Math.max(bound, 1 + depth(target));
    }
    depths[index] = bound;
    return bound;
  }

  let bound = 0;
  for (const state of states) {
    if (state.accepted === NO_MATCH) continue;
    for (const { target } of state.transitions) {
      bound = Math.max(bound, depth(target));
    }
  }
  return bound;
}

/**
 * Emit executable TypeScript for one ordered token decision. The generated
 * functions contain numeric state cases and byte comparisons, with no
 * imports or runtime pattern parsing.
 */
export function compileByteTokenMachineSource(
  definitions: readonly Pattern[],
  { requireBoundedReplay = false }: { readonly requireBoundedReplay?: boolean } = {},
): string {
  const states = new Determinizer(joinPatterns(definitions)).build();
  const lines = [
    "// AUTO-GENERATED FILE - DO NOT EDIT",
    "export const BYTE_TOKEN_START = 0;",
    ...(requireBoundedReplay ? ["export const BYTE_TOKEN_MAX_REPLAY = " + maximumReplay(states) + ";"] : []),
    "",
    "export function acceptedByteToken(state: number): number {",
    "  switch (state) {",
  ];
  for (const [index, { accepted }] of states.entries()) {
    if (accepted !== NO_MATCH) lines.push("    case " + index + ": return " + accepted + ";");
  }
  lines.push(
    "    default: return -1;",
    "  }",
    "}",
    "",
    "export function advanceByteToken(state: number, byte: number): number {",
    "  if (!Number.isInteger(byte) || byte < 0 || byte > 255) return -1;",
    "  switch (state) {",
  );
  for (const [index, { transitions }] of states.entries()) {
    if (transitions.length === 0) continue;
    lines.push("    case " + index + ":");
    for (const { low, high, target } of transitions) {
      const condition = low === high ? "byte === " + low : "byte >= " + low + " && byte <= " + high;
      lines.push("      if (" + condition + ") return " + target + ";");
    }
    lines.push("      return -1;");
  }
  lines.push("    default: return -1;", "  }", "}", "");
  return lines.join("\n");
}
