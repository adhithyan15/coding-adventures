/**
 * Host isolation -- keeping JavaScript's object model out of Starlark.
 *
 * ==========================================================================
 * Why this module exists
 * ==========================================================================
 *
 * A Starlark program is untrusted input, but its values are JavaScript values.
 * Every ordinary JavaScript object inherits from ``Object.prototype``, so the
 * innocent-looking lookups ``name in store`` and ``store[name]`` also find
 * things nobody put in the store:
 *
 * | Program writes      | A naive lookup returns                  |
 * |---------------------|-----------------------------------------|
 * | ``d["constructor"]``| the host's ``Object`` function          |
 * | ``d.__proto__``     | the host's ``Object.prototype``         |
 * | ``[]["__proto__"]`` | the host's ``Array.prototype``          |
 *
 * With the second one a program can add properties to *every* object in the
 * host process (CWE-1321, prototype pollution).
 *
 * The rules, which every handler and builtin follows:
 *
 * 1. Read only **own** properties ({@link hasOwn}, {@link getOwn}).
 * 2. Write only by defining own properties ({@link setOwn}), because plain
 *    assignment to ``__proto__`` re-parents an object instead of storing.
 * 3. Only a dict has keys ({@link isDict}); only a host callable can be
 *    called ({@link isHostCallable}). Everything else is opaque.
 * 4. A sequence index is an integer, never a property name ({@link toIndex}).
 * 5. Turning a value into text never calls a method found on that value
 *    ({@link toText}).
 *
 * @module
 */

import type { VMValue } from "@coding-adventures/virtual-machine";
import { VMTypeError } from "@coding-adventures/virtual-machine";

import {
  StarlarkFunction,
  StarlarkIterator,
  starlarkTypeName,
  starlarkValueRepr,
} from "./types.js";
import { Walk } from "./limits.js";

/** True when ``key`` is a property of ``store`` itself, not of a prototype. */
export function hasOwn(store: object, key: string): boolean {
  return Object.prototype.hasOwnProperty.call(store, key);
}

/** The own property ``key`` of ``store``, or ``undefined``. */
export function getOwn<T>(store: Record<string, T>, key: string): T | undefined {
  return hasOwn(store, key) ? store[key] : undefined;
}

/**
 * Store ``value`` under ``key`` as an ordinary own property.
 *
 * ``store["__proto__"] = v`` runs the inherited ``__proto__`` setter.
 * ``Object.defineProperty`` has no such special case.
 */
export function setOwn<T>(store: Record<string, T>, key: string, value: T): void {
  Object.defineProperty(store, key, {
    value,
    writable: true,
    enumerable: true,
    configurable: true,
  });
}

/** A record literal or a null-prototype object: not a class instance. */
function isPlainObject(value: unknown): value is Record<string, unknown> {
  if (typeof value !== "object" || value === null) return false;
  const prototype = Object.getPrototypeOf(value);
  return prototype === Object.prototype || prototype === null;
}

/**
 * A built-in or bound method: a record holding a JavaScript function.
 *
 * A program cannot forge one, because no Starlark expression produces a
 * JavaScript function -- ``{"implementation": "x"}`` is just a dict.
 */
export function isHostCallable(
  value: unknown,
): value is { name?: unknown; implementation: (...args: VMValue[]) => VMValue } {
  return (
    isPlainObject(value) &&
    hasOwn(value, "implementation") &&
    typeof value["implementation"] === "function"
  );
}

/** A Starlark dict: the only value whose keys a program may see. */
export function isDict(value: unknown): value is Record<string, VMValue> {
  return isPlainObject(value) && !isHostCallable(value);
}

/**
 * The property name under which a dict stores ``key``.
 *
 * Dicts, functions and other objects are unhashable, as in the Starlark spec.
 * An operation that makes many keys passes one ``walk`` to all of them.
 */
export function toKey(key: unknown, walk?: Walk): string {
  if (typeof key === "object" && key !== null && !Array.isArray(key)) {
    throw new VMTypeError("unhashable type used as a dict key");
  }
  if (typeof key === "function") {
    throw new VMTypeError("unhashable type used as a dict key");
  }
  return toText(key, walk);
}

/** A list or string index. Property names and fractions are refused. */
export function toIndex(key: unknown): number {
  if (typeof key !== "number" || !Number.isInteger(key)) {
    throw new VMTypeError(
      `Index must be an integer, not ${starlarkTypeName(key as VMValue)}`,
    );
  }
  return key;
}

/** The text a built-in function shows: its name, never its source code. */
export function describeHostCallable(value: { name?: unknown }): string {
  const name = typeof value.name === "string" ? value.name : "?";
  return `<built-in function ${name}>`;
}

/**
 * ``String(value)`` without the hooks.
 *
 * ``String(x)`` calls ``x.toString``, which on a dict is whatever the program
 * stored there, and on a JavaScript function prints its source code. This
 * gives the same text for ordinary values and fixed text for the rest.
 * ``walk`` stops cycles, deep nesting and runaway length.
 */
export function toText(value: unknown, walk: Walk = new Walk()): string {
  if (Array.isArray(value)) {
    if (walk.isOpen(value)) return walk.leaf("[...]");
    return walk.inside(value, () => {
      // The commas, and never less than one: a list of one item (or none)
      // prints no comma but still costs a visit (CWE-407).
      walk.charge(Math.max(1, value.length - 1));
      return value
        .map((item) =>
          item === null || item === undefined ? "" : toText(item, walk),
        )
        .join(",");
    });
  }
  if (typeof value === "function") return walk.leaf("<host function>");
  if (typeof value === "object" && value !== null) {
    if (value instanceof StarlarkFunction) return walk.leaf(value.toString());
    if (value instanceof StarlarkIterator) return walk.leaf(value.toString());
    if (isHostCallable(value)) return walk.leaf(describeHostCallable(value));
    // A dict shows its entries. Anything else here was injected by the host.
    return isDict(value)
      ? starlarkValueRepr(value, walk)
      : walk.leaf("<host object>");
  }
  return walk.leaf(String(value));
}
