/**
 * `toStrictEqual` (src/strict_equal.ts).  It was once an alias of `toEqual`, so
 * every row that says "differs" here passed by mistake.
 */
import { describe, it } from "node:test";
import { runInNewContext } from "node:vm";
import { expect } from "../dist/matchers.js";

class Point {
  readonly x: number;
  readonly y: number;
  constructor(x: number, y: number) {
    this.x = x;
    this.y = y;
  }
}
class Bytes extends Uint8Array {}
class List extends Array {}

/** Both directions: strictness must not depend on which side is "actual". */
function differs(a: unknown, b: unknown): void {
  expect(a).not.toStrictEqual(b);
  expect(b).not.toStrictEqual(a);
  expect(() => expect(a).toStrictEqual(b)).toThrow("to strictly equal");
}
function same(a: unknown, b: unknown): void {
  expect(a).toStrictEqual(b);
  expect(b).toStrictEqual(a);
}

describe("toStrictEqual is strict", () => {
  it("strict: null is not undefined", () => {
    differs(null, undefined);
    differs({ a: null }, { a: undefined });
    differs([null], [undefined]);
    same(null, null);
    same(undefined, undefined);
  });

  it("strict: prototypes count", () => {
    differs(new Point(1, 2), { x: 1, y: 2 });
    differs(Object.create(null), {});
    differs(List.from([1]), [1]);
    same(new Point(1, 2), new Point(1, 2));
    differs(new Point(1, 2), new Point(1, 3));
  });

  it("strict: typed-array subclasses, kinds and contents", () => {
    differs(new Bytes([1, 2]), new Uint8Array([1, 2]));
    differs(new Uint8Array([1]), new Int8Array([1]));
    differs(new Uint8Array([1]), new Uint8Array([2]));
    differs(new Uint8Array([1]), new Uint8Array([1, 2]));
    differs(new Float64Array([0]), new Float64Array([-0]));
    same(new Float64Array([NaN]), new Float64Array([NaN]));
    same(new Bytes([1]), new Bytes([1]));
    differs(Object.assign(new Uint8Array([1]), { tag: 1 }), new Uint8Array([1]));
  });

  it("strict: array holes are not undefined elements", () => {
    // eslint-disable-next-line no-sparse-arrays
    differs([, 1], [undefined, 1]);
    differs(new Array(2), new Array(3));
    // eslint-disable-next-line no-sparse-arrays
    same([, 1], [, 1]);
    differs(Object.assign([1], { extra: true }), [1]);
  });

  it("strict: own keys only, undefined values and symbol keys count", () => {
    differs({ a: undefined }, {});
    differs({ a: undefined }, { b: undefined });
    const key = Symbol("k");
    differs({ [key]: 1 }, { [key]: 2 });
    differs({ [key]: 1 }, {});
    same({ [key]: 1 }, { [key]: 1 });
    // A non-enumerable property is not part of the data.
    same(Object.defineProperty({}, "hidden", { value: 1 }), {});
  });

  it("strict: primitives, functions and symbols are themselves only", () => {
    differs(0, -0);
    differs(1, "1");
    differs(1n, 1);
    differs(Symbol("a"), Symbol("a"));
    differs(
      () => 1,
      () => 1,
    );
    differs({}, null);
    same(NaN, NaN);
  });

  it("strict: dates, regexps, URLs and boxed primitives", () => {
    differs(new Date(0), new Date(1));
    same(new Date(0), new Date(0));
    same(new Date(NaN), new Date(NaN));
    differs(/a/g, /a/);
    differs(/a/, /b/);
    same(/a/g, /a/g);
    differs(new URL("http://a.test/"), new URL("http://b.test/"));
    same(new URLSearchParams("a=1"), new URLSearchParams("a=1"));
    differs(new Number(1), new Number(2));
    differs(new Number(1), 1);
    same(new String("a"), new String("a"));
  });

  it("strict: buffers and views", () => {
    const buffer = (...bytes: number[]): ArrayBuffer => new Uint8Array(bytes).buffer;
    differs(buffer(1), buffer(2));
    same(buffer(1), buffer(1));
    differs(new SharedArrayBuffer(1), new SharedArrayBuffer(2));
    differs(new DataView(buffer(1)), new DataView(buffer(2)));
    same(new DataView(buffer(1)), new DataView(buffer(1)));
  });

  it("strict: maps and sets ignore order but not strictness", () => {
    same(new Set([1, { a: 1 }, { a: 2 }]), new Set([{ a: 2 }, { a: 1 }, 1]));
    differs(new Set([null]), new Set([undefined]));
    differs(new Set([{ a: 1 }]), new Set([new Point(1, 1)]));
    differs(new Set([1]), new Set([1, 2]));
    same(new Map([[{ k: 1 }, 1], [{ k: 2 }, 2]]), new Map([[{ k: 2 }, 2], [{ k: 1 }, 1]]));
    same(new Map([["a", 1]]), new Map([["a", 1]]));
    differs(new Map([["a", null]]), new Map([["a", undefined]]));
    differs(new Map([["a", 1]]), new Map([["b", 1]]));
    differs(new Map(), new Map([["a", 1]]));
  });

  it("strict: errors compare name, message, cause and own keys", () => {
    same(new Error("x"), new Error("x"));
    differs(new Error("x"), new Error("y"));
    differs(new Error("x"), new TypeError("x"));
    differs(new Error("x", { cause: 1 }), new Error("x", { cause: 2 }));
    differs(new Error("x", { cause: undefined }), new Error("x"));
    differs(Object.assign(new Error("x"), { code: 1 }), new Error("x"));
    differs(new AggregateError([1], "x"), new AggregateError([2], "x"));
  });

  it("strict: opaque objects are equal only to themselves", () => {
    const weak = new WeakMap();
    same(weak, weak);
    differs(new WeakMap(), new WeakMap());
    differs(new WeakSet(), new WeakSet());
    differs(Promise.resolve(1), Promise.resolve(1));
    // Same prototype, different built-in tag.
    differs(Object.create(Date.prototype, { [Symbol.toStringTag]: { value: "Other" } }), new Date(0));
  });

  it("strict: cycles end, and a failed guess in a set is not remembered", () => {
    const ring = (value: number): { value: number; self?: unknown } => {
      const node: { value: number; self?: unknown } = { value };
      node.self = node;
      return node;
    };
    same(ring(1), ring(1));
    differs(ring(1), ring(2));
    const shared = { n: 1 };
    const other = { n: 2 };
    same([shared, shared], [{ n: 1 }, { n: 1 }]);
    differs(new Set([shared, other]), new Set([{ n: 1 }, { n: 3 }]));
  });

  it("strict: asymmetric matchers still match, on either side", () => {
    expect({ id: 7 }).toStrictEqual({ id: expect.any(Number) });
    expect({ id: expect.any(Number) }).toStrictEqual({ id: 7 });
    expect({ id: "7" }).not.toStrictEqual({ id: expect.any(Number) });
  });

  it("strict: works through resolves and across realms of one kind", async () => {
    await expect(Promise.resolve(null)).resolves.not.toStrictEqual(undefined);
    // Two objects of the same foreign realm share its prototypes.
    const foreign = runInNewContext("[new Date(5), new Date(5), /x/]") as unknown[];
    same(foreign[0], foreign[1]);
  });

  it("toEqual keeps its forgiving rules", () => {
    expect(null).toEqual(undefined);
    expect(new Point(1, 2)).toEqual({ x: 1, y: 2 });
    expect(new Bytes([1])).toEqual(new Uint8Array([1]));
  });
});
