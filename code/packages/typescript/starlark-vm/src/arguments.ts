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
import { starlarkTypeName } from "./types.js";

/** The error for an argument of the wrong type. */
export function wrongType(fn: string, expected: string, value: unknown): VMTypeError {
  return new VMTypeError(
    `${fn}() expects ${expected}, not ${starlarkTypeName(value as VMValue)}`,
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
export function orderKey(fn: string, value: unknown): number | string {
  if (typeof value === "number" || typeof value === "string") return value;
  if (typeof value === "boolean") return Number(value);
  if (Array.isArray(value)) return toText(value);
  throw wrongType(fn, "comparable values", value);
}
