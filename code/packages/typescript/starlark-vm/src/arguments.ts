/**
 * Argument checking for built-ins and methods.
 *
 * A builtin receives whatever the program passed. Using it unchecked leaves
 * JavaScript to fail, with a ``TypeError`` or ``RangeError`` that is not a
 * {@link VMTypeError}: an embedder catching VM errors misses it, and its text
 * names host internals (CWE-703, CWE-209). Each check here returns the value
 * with its real type, or raises an error phrased in Starlark type names.
 *
 * ``fn`` is the name the program called, for the message.
 *
 * @module
 */

import type { VMValue } from "@coding-adventures/virtual-machine";
import { VMTypeError } from "@coding-adventures/virtual-machine";

import { toText } from "./isolation.js";
import type { Walk } from "./limits.js";
import { starlarkTypeName } from "./types.js";

/** The error for an argument of the wrong type. */
export function wrongType(fn: string, expected: string, value: unknown): VMTypeError {
  return new VMTypeError(
    `${fn}() expects ${expected}, not ${starlarkTypeName(value as VMValue)}`,
  );
}

/**
 * The fewest and most arguments each method takes. ``format`` takes any
 * number. A method missing from this table cannot be called at all, so a new
 * one cannot skip the check by accident.
 */
const METHOD_ARITY: Record<string, Record<string, [number, number]>> = {
  string: {
    upper: [0, 0],
    lower: [0, 0],
    strip: [0, 0],
    lstrip: [0, 0],
    rstrip: [0, 0],
    startswith: [1, 1],
    endswith: [1, 1],
    split: [0, 1],
    join: [1, 1],
    replace: [2, 2],
    find: [1, 1],
    count: [1, 1],
    format: [0, Infinity],
    title: [0, 0],
    capitalize: [0, 0],
    isdigit: [0, 0],
    isalpha: [0, 0],
  },
  list: {
    append: [1, 1],
    extend: [1, 1],
    insert: [2, 2],
    pop: [0, 1],
    remove: [1, 1],
    index: [1, 1],
    clear: [0, 0],
  },
  dict: {
    keys: [0, 0],
    values: [0, 0],
    items: [0, 0],
    get: [1, 2],
    pop: [1, 2],
    update: [1, 1],
    setdefault: [1, 2],
  },
};

/** Refuse a method call with too few or too many arguments. */
export function checkMethodArity(
  kind: "string" | "list" | "dict",
  name: string,
  count: number,
): void {
  const [fewest, most] = METHOD_ARITY[kind]![name] ?? [0, -1];
  if (count >= fewest && count <= most) return;
  const expected = fewest === most ? `${fewest}` : `${fewest} to ${most}`;
  throw new VMTypeError(
    `${name}() takes ${expected} arguments (${count} given)`,
  );
}

/** A list (or tuple). */
export function requireList(fn: string, value: unknown): VMValue[] {
  if (!Array.isArray(value)) throw wrongType(fn, "a list", value);
  return value;
}

/** A list, or a string taken character by character. */
export function requireSequence(fn: string, value: unknown): VMValue[] {
  if (typeof value === "string") return [...value];
  if (!Array.isArray(value)) throw wrongType(fn, "a list or string", value);
  return value;
}

/** An integer. Booleans are not integers in Starlark. */
export function requireInt(fn: string, value: unknown): number {
  if (typeof value !== "number" || !Number.isInteger(value)) {
    throw wrongType(fn, "an int", value);
  }
  return value;
}

/** An int or float. */
export function requireNumber(fn: string, value: unknown): number {
  if (typeof value !== "number") throw wrongType(fn, "a number", value);
  return value;
}

/** A string. */
export function requireString(fn: string, value: unknown): string {
  if (typeof value !== "string") throw wrongType(fn, "a string", value);
  return value;
}

/**
 * What ``min`` and ``max`` compare for a value. Lists become text first, so
 * that JavaScript never converts their elements itself.
 */
export function orderKey(
  fn: string,
  value: unknown,
  walk?: Walk,
): number | string {
  if (typeof value === "number" || typeof value === "string") return value;
  if (typeof value === "boolean") return Number(value);
  if (Array.isArray(value)) return toText(value, walk);
  throw wrongType(fn, "comparable values", value);
}
