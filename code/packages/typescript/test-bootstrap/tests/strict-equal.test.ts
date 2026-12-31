/**
 * `toStrictEqual` (src/strict_equal.ts).  It was once an alias of `toEqual`, so
 * every row that says "differs" here passed by mistake.
 */
import { describe, it } from "node:test";
import { runInNewContext } from "node:vm";
import { createSecretKey, webcrypto } from "node:crypto";
import { MIMEType } from "node:util";
import { expect } from "../dist/matchers.js";
import { MAX_COMPARE_DEPTH, MAX_MATCHER_MEMBERS } from "../dist/strict_equal.js";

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
/** No answer: neither the matcher nor its `.not` may pass, either way round. */
function uncomparable(a: unknown, b: unknown): void {
  for (const [x, y] of [[a, b], [b, a]]) {
    expect(() => expect(x).toStrictEqual(y)).toThrow("uncomparable");
    expect(() => expect(x).not.toStrictEqual(y)).toThrow("uncomparable");
  }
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
    uncomparable(new WeakMap(), new WeakMap());
    uncomparable(new WeakSet(), new WeakSet());
    uncomparable(Promise.resolve(1), Promise.resolve(1));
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

  it("strict: DOMException compares name, message and cause", () => {
    differs(new DOMException("a", "AbortError"), new DOMException("b", "AbortError"));
    differs(new DOMException("a", "AbortError"), new DOMException("a", "DataError"));
    differs(new DOMException("a", { cause: 1 }), new DOMException("a", { cause: 2 }));
    same(new DOMException("a", "AbortError"), new DOMException("a", "AbortError"));
  });

  // Each pair holds different state where no key shows it.  Neither "equal" nor
  // "different" may be claimed, and each value must still equal itself.
  const key = () => webcrypto.subtle.generateKey({ name: "AES-GCM", length: 128 }, true, ["encrypt"]);
  class Secret {
    #value: number;
    constructor(value: number) {
      this.#value = value;
    }
    read(): number {
      return this.#value;
    }
  }
  class Amount extends Number {
    #unit: string;
    constructor(unit: string) {
      super(1);
      this.#unit = unit;
    }
    unit(): string {
      return this.#unit;
    }
  }
  class Tagged {
    get [Symbol.toStringTag]() {
      return "Tagged";
    }
  }
  const hidden: [string, () => unknown, () => unknown][] = [
    ["secret KeyObject", () => createSecretKey(Buffer.from("a")), () => createSecretKey(Buffer.from("b"))],
    ["Headers", () => new Headers({ a: "1" }), () => new Headers({ a: "2" })],
    ["array iterator", () => [1][Symbol.iterator](), () => [2][Symbol.iterator]()],
    ["map iterator", () => new Map([[1, 1]]).entries(), () => new Map([[2, 2]]).entries()],
    ["Intl.Locale", () => new Intl.Locale("en"), () => new Intl.Locale("fr")],
    ["MIMEType", () => new MIMEType("text/a"), () => new MIMEType("text/b")],
    ["private field", () => new Secret(1), () => new Secret(2)],
    ["private field on a built-in", () => new Amount("m"), () => new Amount("s")],
    ["AbortSignal", () => AbortSignal.abort(1), () => AbortSignal.abort(2)],
    ["own toStringTag", () => new Tagged(), () => new Tagged()],
    ["prototype without a constructor", () => Object.create({ a: 1 }), () => Object.create({ a: 1 })],
  ];
  for (const [what, one, other] of hidden) {
    it(`strict: hidden state fails closed: ${what}`, () => {
      const value = one();
      // Two `Object.create` calls make two prototypes: that difference is visible.
      (what === "prototype without a constructor" ? differs : uncomparable)(value, other());
      same(value, value);
      same({ held: [value] }, { held: [value] });
    });
  }

  it("strict: hidden state fails closed: CryptoKey", async () => {
    const value = await key();
    uncomparable(value, await key());
    same(value, value);
  });

  it("strict: plain objects, arguments, user classes and foreign plain objects compare by keys", () => {
    class Point3 extends Point {}
    function Old(this: { a: number }, a: number) {
      this.a = a;
    }
    const old = (a: number) => new (Old as unknown as new (a: number) => object)(a);
    const args = function (..._: number[]) {
      return arguments;
    };
    same(new Point3(1, 2), new Point3(1, 2));
    same(old(1), old(1));
    differs(old(1), old(2));
    same(args(1), args(1));
    differs(args(1), args(2));
    const colour = class {
      readonly css = "#fff";
    };
    same(new colour(), new colour());
    const foreign = runInNewContext("[{ a: 1 }, { a: 1 }, { a: 2 }]") as object[];
    same(foreign[0], foreign[1]);
    differs(foreign[0], foreign[2]);
  });

  it("strict: a matcher does not steal the partner of an exact member", () => {
    const any = () => expect.any(Number);
    expect(() => expect(new Set([1, 2])).not.toStrictEqual(new Set([any(), 1]))).toThrow("not expected");
    same(new Set([1, 2]), new Set([any(), 1]));
    same(new Set([1, 2]), new Set([2, any()]));
    // The first matcher's first choice has to be taken back.
    same(new Set([1, "a"]), new Set([expect.anything(), any()]));
    same(new Set([{ n: 1 }, { n: 2 }]), new Set([{ n: any() }, { n: 1 }]));
    same(new Map([["a", 1], ["b", 2]]), new Map<unknown, unknown>([[expect.any(String), any()], ["a", 1]]));
    differs(new Set([1, 2]), new Set([any(), 3]));
    differs(new Set([1, "a"]), new Set([any(), any()]));
    // A matcher nested in a Set, a Map or an object is still found.
    same(new Set([new Set([1]), new Set([2])]), new Set([new Set([any()]), new Set([1])]));
  });

  it("strict: shared structure is compared once, not once per path", () => {
    const tower = (levels: number): unknown => {
      let node: unknown = { leaf: 1 };
      for (let i = 0; i < levels; i++) node = { left: node, right: node };
      return node;
    };
    // 2^200 paths: only remembering proven pairs can finish this.
    same(tower(200), tower(200));
    differs(tower(200), tower(199));
  });

  it("strict: a success that leaned on an open pair is not remembered", () => {
    type Node = { n: number; next?: Node };
    const ring = (first: number, second: number): Node => {
      const a: Node = { n: first };
      const b: Node = { n: second, next: a };
      a.next = b;
      return a;
    };
    const [x, y] = [ring(1, 2), ring(1, 3)];
    differs(new Set([x, x.next]), new Set([y, y.next]));
    same(new Set([x, x.next]), new Set([ring(1, 2).next, ring(1, 2)]));
  });

  it("strict: past its limits the comparison throws, with .not as well", () => {
    const chain = (levels: number): unknown => {
      let node: unknown = null;
      for (let i = 0; i < levels; i++) node = { node };
      return node;
    };
    same(chain(MAX_COMPARE_DEPTH - 1), chain(MAX_COMPARE_DEPTH - 1));
    const gave = (run: () => void) => expect(run).toThrow("comparison gave up");
    gave(() => expect(chain(MAX_COMPARE_DEPTH + 2)).toStrictEqual(chain(MAX_COMPARE_DEPTH + 2)));
    gave(() => expect(chain(MAX_COMPARE_DEPTH + 2)).not.toStrictEqual(chain(MAX_COMPARE_DEPTH + 2)));
    gave(() => expect(new Set([chain(MAX_COMPARE_DEPTH + 2)])).not.toStrictEqual(new Set([chain(MAX_COMPARE_DEPTH + 2)])));
    const matchers = Array.from({ length: MAX_MATCHER_MEMBERS + 1 }, () => expect.any(Number));
    const numbers = matchers.map((_, i) => i);
    gave(() => expect(new Set(numbers)).toStrictEqual(new Set(matchers)));
    // Every member is equal to none of the others: all pairs get tried.
    const many = (tag: number) => new Set(Array.from({ length: 4000 }, (_, i) => ({ i, tag })));
    gave(() => expect(many(1)).not.toStrictEqual(new Set([...many(1)].map((m) => ({ ...m })).reverse())));
  });

  it("a passing assertion never describes the value", () => {
    let described = 0;
    const value = {
      toJSON: () => ++described,
    };
    expect(value).toEqual(value);
    expect(value).toStrictEqual(value);
    expect(value).toBeTruthy();
    expect([value]).toContainEqual(value);
    expect({ value }).toHaveProperty("value", value);
    expect(described).toBe(0);
    expect(() => expect(value).not.toStrictEqual(value)).toThrow("not expected");
    expect(described).toBeGreaterThan(0);
  });

  it("toEqual keeps its forgiving rules", () => {
    expect(null).toEqual(undefined);
    expect(new Point(1, 2)).toEqual({ x: 1, y: 2 });
    expect(new Bytes([1])).toEqual(new Uint8Array([1]));
  });
});
