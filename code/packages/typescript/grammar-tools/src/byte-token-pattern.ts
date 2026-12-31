/**
 * Lower the byte-pattern dialect of VER04za into an ordered graph for the
 * scanner emitter. This module operates on grammar data at build time.
 */
import type { TokenDefinition } from "./token-grammar.js";

const MAX_PATTERN_LENGTH = 512;
const MAX_GROUP_DEPTH = 32;
const MAX_EXACT_REPEAT = 32;
const MAX_OPERATIONS = 2048;
const BYTE_VALUES = 256;
const ESCAPABLE_PUNCTUATION = "\\./[]^$*+?(){}|-";

type FailureKind = "syntax" | "unsupported" | "nullable" | "limit";
type ByteRange = readonly [low: number, high: number];

export class ByteTokenPatternError extends Error {
  constructor(readonly kind: FailureKind, readonly offset: number) {
    super("Byte token pattern " + kind + " at offset " + offset + ".");
    this.name = "ByteTokenPatternError";
  }
}

export type ByteTokenOperation =
  | { readonly kind: "accept" }
  | { readonly kind: "byte"; readonly ranges: readonly ByteRange[]; readonly next: number }
  | { readonly kind: "split"; readonly first: number; readonly second: number };

/** Ordered edges are operation indices. A byte edge advances by one byte. */
export interface ByteTokenProgram {
  readonly entry: number;
  readonly operations: readonly ByteTokenOperation[];
}

type PatternNode = { readonly nullable: boolean } & (
  | { readonly kind: "byte"; readonly ranges: readonly ByteRange[] }
  | { readonly kind: "sequence" | "choice"; readonly children: readonly PatternNode[] }
  | {
      readonly kind: "repeat";
      readonly child: PatternNode;
      readonly minimum: number;
      readonly maximum: number | undefined;
    }
);

function asciiByte(pattern: string, offset: number): number {
  const value = pattern.charCodeAt(offset);
  if (value > 0x7f) throw new ByteTokenPatternError("unsupported", offset);
  return value;
}

function byteNode(ranges: ByteRange[]): PatternNode {
  for (const range of ranges) Object.freeze(range);
  return { kind: "byte", ranges: Object.freeze(ranges), nullable: false };
}

function oneByte(value: number): PatternNode {
  return byteNode([[value, value]]);
}

/** Shared class ranges keep repeated byte decisions compact and deterministic. */
function classRanges(members: Uint8Array, negated: boolean): ByteRange[] {
  const ranges: ByteRange[] = [];
  const excluded = Number(negated);
  let low = 0;
  while (low < BYTE_VALUES) {
    if (members[low] === excluded) {
      low++;
      continue;
    }
    let high = low;
    while (high + 1 < BYTE_VALUES && members[high + 1] !== excluded) high++;
    ranges.push([low, high]);
    low = high + 1;
  }
  return ranges;
}

/** Parse only the admitted syntax, with one recursive call per nested group. */
class PatternReader {
  private offset = 0;

  constructor(private readonly pattern: string) {}

  read(): PatternNode {
    const node = this.choice(0);
    if (this.offset !== this.pattern.length) this.fail("syntax");
    return node;
  }

  private fail(kind: FailureKind, offset = this.offset): never {
    throw new ByteTokenPatternError(kind, offset);
  }

  private take(value: string): boolean {
    if (this.pattern[this.offset] !== value) return false;
    this.offset++;
    return true;
  }

  private choice(depth: number): PatternNode {
    const children = [this.sequence(depth)];
    while (this.take("|")) children.push(this.sequence(depth));
    if (children.length === 1) return children[0];
    return { kind: "choice", children, nullable: children.some((child) => child.nullable) };
  }

  private sequence(depth: number): PatternNode {
    const children: PatternNode[] = [];
    while (this.offset < this.pattern.length) {
      const next = this.pattern[this.offset];
      if (next === "|" || next === ")") break;
      children.push(this.repetition(this.atom(depth)));
    }
    if (children.length === 0) this.fail("syntax");
    if (children.length === 1) return children[0];
    return { kind: "sequence", children, nullable: children.every((child) => child.nullable) };
  }

  private atom(depth: number): PatternNode {
    const start = this.offset;
    switch (this.pattern[start]) {
      case "(":
        if (!this.pattern.startsWith("(?:", start)) this.fail("unsupported");
        if (depth === MAX_GROUP_DEPTH) this.fail("limit");
        this.offset += 3;
        const body = this.choice(depth + 1);
        if (!this.take(")")) this.fail("syntax");
        return body;
      case "[":
        this.offset++;
        return this.byteClass();
      case ".":
      case "^":
      case "$":
        return this.fail("unsupported");
      case "*":
      case "+":
      case "?":
      case "{":
      case "}":
      case "]":
        return this.fail("syntax");
      default:
        return oneByte(this.readByte());
    }
  }

  private repetition(child: PatternNode): PatternNode {
    const start = this.offset;
    let minimum: number;
    let maximum: number | undefined;
    if (this.take("?")) {
      minimum = 0;
      maximum = 1;
    } else if (this.take("*")) {
      minimum = 0;
    } else if (this.take("+")) {
      minimum = 1;
    } else if (this.take("{")) {
      minimum = this.exactCount(start);
      maximum = minimum;
    } else {
      return child;
    }
    if (child.nullable) this.fail("nullable", start);
    const modifier = this.pattern[this.offset];
    if (modifier !== undefined && "?*+{".includes(modifier)) this.fail("unsupported");
    return { kind: "repeat", child, minimum, maximum, nullable: minimum === 0 };
  }

  private exactCount(start: number): number {
    const digits = this.offset;
    let count = 0;
    while (this.offset < this.pattern.length) {
      const digit = this.pattern.charCodeAt(this.offset) - 0x30;
      if (digit < 0 || digit > 9) break;
      count = count * 10 + digit;
      if (count > MAX_EXACT_REPEAT) this.fail("limit", start);
      this.offset++;
    }
    if (this.offset === digits) this.fail("syntax");
    if (this.pattern[this.offset] === ",") this.fail("unsupported");
    if (!this.take("}")) this.fail("syntax");
    return count;
  }

  private byteClass(): PatternNode {
    const negated = this.take("^");
    const start = this.offset;
    const members = new Uint8Array(BYTE_VALUES);
    while (!this.take("]")) {
      const low = this.readByte();
      let high = low;
      if (this.pattern[this.offset] === "-" && this.pattern[this.offset + 1] !== "]") {
        this.offset++;
        high = this.readByte();
        if (high < low) this.fail("syntax");
      }
      members.fill(1, low, high + 1);
    }
    if (this.offset === start + 1) this.fail("syntax", start);
    return byteNode(classRanges(members, negated));
  }

  private readByte(): number {
    const start = this.offset;
    if (start === this.pattern.length) this.fail("syntax");
    this.offset++;
    if (this.pattern[start] !== "\\") return asciiByte(this.pattern, start);
    const escaped = this.pattern[this.offset];
    if (escaped === undefined) this.fail("syntax");
    this.offset++;
    switch (escaped) {
      case "n": return 0x0a;
      case "r": return 0x0d;
      case "t": return 0x09;
      default:
        if (ESCAPABLE_PUNCTUATION.includes(escaped)) return escaped.charCodeAt(0);
        return this.fail("unsupported", start);
    }
  }
}

/**
 * Each lowering call receives the index of its successful continuation.
 * This lets concatenation share one continuation and lets alternatives
 * select their left edge first, even when the right edge matches more bytes.
 */
class PatternLowerer {
  private readonly operations: ByteTokenOperation[] = [{ kind: "accept" }];

  constructor(private readonly sourceLength: number) {}

  compile(node: PatternNode): ByteTokenProgram {
    const entry = this.lower(node, 0);
    for (const operation of this.operations) Object.freeze(operation);
    return Object.freeze({ entry, operations: Object.freeze(this.operations) });
  }

  private add(operation: ByteTokenOperation): number {
    if (this.operations.length === MAX_OPERATIONS) {
      throw new ByteTokenPatternError("limit", this.sourceLength);
    }
    return this.operations.push(operation) - 1;
  }

  private lower(node: PatternNode, next: number): number {
    switch (node.kind) {
      case "byte":
        return this.add({ kind: "byte", ranges: node.ranges, next });
      case "sequence":
        for (let index = node.children.length - 1; index >= 0; index--) {
          next = this.lower(node.children[index], next);
        }
        return next;
      case "choice": {
        const last = node.children.length - 1;
        let entry = this.lower(node.children[last], next);
        for (let index = last - 1; index >= 0; index--) {
          const first = this.lower(node.children[index], next);
          entry = this.add({ kind: "split", first, second: entry });
        }
        return entry;
      }
      case "repeat":
        if (node.maximum === undefined) {
          // Reserve an edge for the loop. Its body must consume at least one
          // byte on every successful path, so the back edge cannot spin.
          const loop = this.add({ kind: "split", first: next, second: next });
          const body = this.lower(node.child, loop);
          this.operations[loop] = { kind: "split", first: body, second: next };
          return node.minimum === 0 ? loop : body;
        }
        if (node.maximum !== node.minimum) {
          return this.add({ kind: "split", first: this.lower(node.child, next), second: next });
        }
        for (let count = 0; count < node.minimum; count++) next = this.lower(node.child, next);
        return next;
    }
  }
}

/**
 * Compile one definition for the byte-oriented Warrant scanner backend.
 * Whole-scanner analysis must still bound retries across definitions.
 */
export function compileByteTokenPattern(
  { pattern, isRegex }: Pick<TokenDefinition, "pattern" | "isRegex">,
): ByteTokenProgram {
  if (pattern.length > MAX_PATTERN_LENGTH) {
    throw new ByteTokenPatternError("limit", MAX_PATTERN_LENGTH);
  }
  const node: PatternNode = isRegex
    ? new PatternReader(pattern).read()
    : {
        kind: "sequence",
        children: Array.from({ length: pattern.length }, (_, offset) => oneByte(asciiByte(pattern, offset))),
        nullable: pattern.length === 0,
      };
  if (node.nullable) throw new ByteTokenPatternError("nullable", 0);
  return new PatternLowerer(pattern.length).compile(node);
}
