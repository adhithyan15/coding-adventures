/**
 * The hardening of #22704: pairing is complete, a comparison that cannot know
 * says so, and every comparison is bounded.  Each case here once passed, hung,
 * or threw a `RangeError`.
 */
import { describe, it } from "node:test";
import { spawnSync } from "node:child_process";
import process from "node:process";
import { expect } from "../dist/matchers.js";
import {
  AsymmetricMatcher,
  bounded,
  ComparisonLimitError,
  equalsDeep,
  holdsMatcher,
  MAX_COMPARE_DEPTH,
  MAX_COMPARISONS,
  pairUp,
  sameElements,
  type Walk,
} from "../dist/equality.js";

/** A matcher that accepts what `accepts` says, to shape a pairing problem. */
class Accepts extends AsymmetricMatcher {
  private readonly accepts: (actual: unknown, within?: Walk) => boolean;
  constructor(accepts: (actual: unknown, within?: Walk) => boolean) {
    super();
    this.accepts = accepts;
  }
  asymmetricMatch(actual: unknown, within?: Walk): boolean {
    return this.accepts(actual, within);
  }
  describe(): string {
    return "Accepts";
  }
}

/** Both the matcher and its `.not` give up. */
function givesUp(assertion: (not: boolean) => void): void {
  expect(() => assertion(false)).toThrow(ComparisonLimitError);
  expect(() => assertion(true)).toThrow(ComparisonLimitError);
}

const chain = (levels: number, end: unknown = null): unknown => {
  let node = end;
  for (let i = 0; i < levels; i++) node = { node };
  return node;
};

describe("Set and Map pairing is complete", () => {
  class P {
    readonly x: number;
    constructor(x: number) {
      this.x = x;
    }
  }

  it("a matcher may take back the partner of a plain-equal member", () => {
    const actual = new Set([new P(1), { x: 1 }]);
    const expected = new Set([{ x: 1 }, expect.any(P)]);
    expect(actual).toEqual(expected);
    expect(() => expect(actual).not.toEqual(expected)).toThrow("not expected");
    const bytes = new Set([Buffer.from([1]), new Uint8Array([1])]);
    const wanted = new Set([new Uint8Array([1]), expect.any(Buffer)]);
    expect(bytes).toEqual(wanted);
    expect(() => expect(bytes).not.toEqual(wanted)).toThrow("not expected");
  });

  it("finds a matcher that sits in an error's cause", () => {
    const error = (cause: unknown) => new Error("m", { cause });
    const actual = new Set([error(1), error(2)]);
    const expected = new Set([error(expect.any(Number)), error(1)]);
    expect(actual).toStrictEqual(expected);
    expect(() => expect(actual).not.toStrictEqual(expected)).toThrow("not expected");
    for (const [field, held] of [["cause", error(expect.anything())], ["errors", new AggregateError([expect.anything()])]] as const) {
      expect([field, holdsMatcher(held)]).toEqual([field, true]);
    }
    expect(holdsMatcher(new AggregateError([1], "m", { cause: 2 }))).toBe(false);
  });

  it("follows a long augmenting path without recursion", () => {
    // Expected j takes j or j + 1, and the last one only 0: every earlier
    // choice has to move up by one.
    const size = 1000;
    const actual = Array.from({ length: size }, (_, i) => i);
    const expected = actual.map((j) => new Accepts((a) => (j === size - 1 ? a === 0 : a === j || a === j + 1)));
    expect(new Set(actual)).toEqual(new Set(expected));
    const two = [new Accepts((a) => a === 1), new Accepts((a) => a === 1)];
    expect(new Set([1, 2])).not.toEqual(new Set(two));
  });

  it("counts every pairing step against the budget", () => {
    // x accepts 1 and 2, y only 1.  Starting pass: x takes 1, y is refused 2;
    // then two steps along the augmenting path.
    const equal = (a: number, e: string): boolean => e === "x" || a === 1;
    const budget = { comparisons: 0 };
    expect(pairUp<number | string>([1, 2], ["x", "y"], budget, equal as (a: unknown, e: unknown) => boolean)).toBe(true);
    expect(budget.comparisons).toBe(4);
    const spent = { comparisons: MAX_COMPARISONS - 3 };
    expect(() => pairUp<number | string>([1, 2], ["x", "y"], spent, equal as (a: unknown, e: unknown) => boolean)).toThrow(
      "comparison gave up",
    );
  });
});

describe("a comparison that cannot know says so", () => {
  const headers = (n: string) => new Headers({ a: n });
  class Money extends Number {
    #note = 1;
    read(): number {
      return this.#note;
    }
  }

  it("a visible difference is still a difference", () => {
    expect(new Money(1)).not.toStrictEqual(new Money(2));
    expect(() => expect(new Money(1)).not.toStrictEqual(new Money(1))).toThrow("uncomparable");
    expect({ n: 1, h: headers("1") }).not.toStrictEqual({ m: 1 });
  });

  it("a trial pairing that cannot know does not spoil a pairing that can be made", () => {
    const [one, two] = [headers("1"), headers("2")];
    const actual = new Set([{ h: one, n: 1 }, { h: two, n: 2 }]);
    expect(actual).toStrictEqual(new Set([{ h: two, n: 2 }, { h: one, n: 1 }]));
    expect(() => expect(actual).not.toStrictEqual(new Set([{ h: two, n: 3 }, { h: one, n: 1 }]))).toThrow("uncomparable");
  });

  it("a chosen toStringTag is not believed", () => {
    const tagged = (tag: string) => Object.defineProperty(new WeakSet(), Symbol.toStringTag, { value: tag });
    for (const tag of ["Arguments", "Array", "Set", "Map", "RegExp", "Error", "ArrayBuffer"]) {
      expect(() => expect(tagged(tag)).toStrictEqual(tagged(tag))).toThrow("uncomparable");
    }
    class Posing extends WeakSet {
      get [Symbol.toStringTag]() {
        return "Set";
      }
    }
    expect(() => expect(new Posing()).toStrictEqual(new Posing())).toThrow("uncomparable");
    // A tag inherited from a bare object, with or without a borrowed constructor.
    for (const extra of [{}, { constructor: WeakSet }]) {
      const proto = { ...extra, [Symbol.toStringTag]: "Arguments" };
      const posing = () => Object.setPrototypeOf(new WeakSet(), proto);
      expect(() => expect(posing()).toStrictEqual(posing())).toThrow("uncomparable");
    }
    // An array is an array, and a plain object is its keys, whatever they say.
    const list = () => Object.defineProperty([1], Symbol.toStringTag, { value: "Date" });
    expect(list()).toStrictEqual(list());
    expect({ [Symbol.toStringTag]: "Set", a: 1 }).toStrictEqual({ [Symbol.toStringTag]: "Set", a: 1 });
    expect(Object.create(Array.prototype)).not.toStrictEqual([]);
  });

  it("the private-name scan reads past comments and space", () => {
    // Each keeps its `#` off the start of a line and away from `{` and `;`.
    // prettier-ignore
    class Commented{/* c */#v = 1}
    // prettier-ignore
    class Modified{static/* d */#v = 1}
    // prettier-ignore
    class Both{/* c */ /* d */ #v = 1; read() { return this. #v; }}
    for (const Hidden of [Commented, Modified, Both]) {
      expect(() => expect(new Hidden()).not.toStrictEqual(new Hidden())).toThrow("uncomparable");
    }
  });

  it("an expected {} is not a Set, a Map or bytes", () => {
    for (const actual of [new Set([1]), new Map([[1, 2]]), new Uint8Array(0), []]) {
      const members = new Set<unknown>([actual, 5]);
      const expected = new Set([{}, expect.any(Number)]);
      expect(members).not.toEqual(expected);
      expect([actual, 5]).not.toEqual([{}, expect.any(Number)]);
    }
    // Class identity is still ignored by toEqual.
    class Empty {}
    expect([new Empty(), 5]).toEqual([{}, expect.any(Number)]);
    expect([new Map(), 5]).not.toEqual([new Set(), expect.any(Number)]);
    expect([new Uint8Array([1]), 5]).toEqual([new Uint8Array([1]), expect.any(Number)]);
    expect([new Int8Array([1]), 5]).toEqual([{ 0: 1 }, expect.any(Number)]);
    expect([null, 5]).not.toEqual([{}, expect.any(Number)]);
  });

  it("a hole in the expected array is not skipped", () => {
    // eslint-disable-next-line no-sparse-arrays
    expect([5, 1]).not.toEqual([, expect.any(Number)]);
    // eslint-disable-next-line no-sparse-arrays
    expect([undefined, 1]).toEqual([, expect.any(Number)]);
  });

  it("a subset assumption does not answer an exact comparison", () => {
    const [a, e] = [{ k: 1, extra: 2 }, { k: 1 }];
    expect({ p: a }).toMatchObject({ p: e });
    expect(() => expect({ p: a, s: new Set([a]) }).toMatchObject({ p: e, s: new Set([e]) })).toThrow("to match object");
  });
});

describe("every comparison is bounded", () => {
  it("cycles inside matchers end", () => {
    const ring = (n: number) => {
      const node: Record<string, unknown> = { n };
      node.self = node;
      return node;
    };
    expect(ring(1)).toEqual(expect.objectContaining(ring(1)));
    expect(ring(1)).not.toEqual(expect.objectContaining(ring(2)));
    expect([ring(1)]).toStrictEqual(expect.arrayContaining([ring(1)]));
    expect(() => {
      throw ring(1);
    }).toThrow(expect.objectContaining(ring(1)));
    // A sample that contains the matcher holding it.
    const sample: Record<string, unknown> = {};
    const matcher = expect.objectContaining(sample);
    sample.self = matcher;
    expect(ring(1)).toEqual(matcher);
  });

  it("a matcher spends the depth of the assertion that holds it", () => {
    // Each half fits under the cap on its own; together they do not.
    const half = Math.ceil(MAX_COMPARE_DEPTH * 0.6);
    const inner = () => expect.objectContaining({ node: chain(half) });
    const actual = chain(half, chain(half + 1));
    expect(chain(half + 1)).toEqual(inner());
    givesUp((not) => (not ? expect(actual).not : expect(actual)).toEqual(chain(half, inner())));
    givesUp((not) => (not ? expect(actual).not : expect(actual)).toStrictEqual(chain(half, inner())));
  });

  it("a matcher spends the budget of the assertion that holds it", () => {
    let seen = 0;
    const probe = new Accepts((_, within) => {
      seen = within!.budget.comparisons;
      return true;
    });
    // 1,000 units for the elements, and 1,000 for listing the keys of each side.
    expect({ bytes: new Uint8Array(16_000), then: 1 }).toStrictEqual({ bytes: new Uint8Array(16_000), then: probe });
    expect(seen).toBeGreaterThan(3000);
    expect(seen).toBeLessThan(3010);
    expect([new Uint8Array(16_000), 1]).toEqual([new Uint8Array(16_000), probe]);
    expect(seen).toBeGreaterThan(1000);
  });

  it("typed-array elements are counted, and extra properties are still compared", () => {
    const budget = { comparisons: 0 };
    expect(sameElements(new Uint8Array(160), new Uint8Array(160), budget)).toBe(true);
    expect(budget.comparisons).toBe(10);
    const view = (extra: PropertyKey, value: number) => Object.assign(new Uint8Array(2), { [extra]: value });
    for (const key of ["name", Symbol.for("tb")]) {
      expect(view(key, 1)).toStrictEqual(view(key, 1));
      expect(view(key, 1)).not.toStrictEqual(view(key, 2));
    }
    // 400 buffers that differ only at their ends: every trial pairing reads 100 kB.
    const many = () =>
      Array.from({ length: 400 }, (_, i) => {
        const bytes = Buffer.alloc(100_000);
        bytes.writeUInt32LE(i, 99_996);
        return bytes;
      });
    givesUp((not) => (not ? expect(new Set(many())).not : expect(new Set(many()))).toStrictEqual(new Set(many().reverse())));
  });

  it("the depth limit is reached before the stack, for Sets and Maps too", () => {
    const sets = (levels: number) => {
      let node: unknown = 1;
      for (let i = 0; i < levels; i++) node = new Set([node]);
      return node;
    };
    const maps = (levels: number, leaf: unknown = 1) => {
      let node = leaf;
      for (let i = 0; i < levels; i++) node = new Map([[1, node]]);
      return node;
    };
    // A Set or Map level counts as two: half the cap fits, the whole cap does not.
    const fits = MAX_COMPARE_DEPTH / 2 - 1;
    const over = MAX_COMPARE_DEPTH - 1;
    const limit = `nested more than ${MAX_COMPARE_DEPTH} levels`;
    expect(sets(fits)).toStrictEqual(sets(fits));
    expect(maps(fits)).toStrictEqual(maps(fits));
    for (const nest of [sets, maps]) {
      expect(() => expect(nest(over)).toStrictEqual(nest(over))).toThrow(limit);
      expect(() => expect(nest(over)).not.toStrictEqual(nest(over))).toThrow(limit);
    }
    expect(() => expect(maps(over)).toEqual(maps(over, expect.any(Number)))).toThrow(limit);
  });

  it("running out of stack is reported as a limit, not as a RangeError", () => {
    const ring = () => {
      const node: unknown[] = [];
      node.push(node);
      return node;
    };
    expect(() => equalsDeep(ring(), ring(), false)).toThrow(ComparisonLimitError);
    const range = () => {
      throw new RangeError("out of range");
    };
    expect(() => bounded(range)).toThrow(RangeError);
  });

  it("a fully connected graph is compared once per pair", () => {
    type Node = { id: number; next: Node[] };
    const graph = (last: number): Node => {
      const nodes: Node[] = Array.from({ length: 12 }, (_, i) => ({ id: i === 11 ? last : 0, next: [] }));
      for (const node of nodes) node.next = nodes.filter((other) => other !== node);
      return nodes[0];
    };
    expect(graph(0)).toStrictEqual(graph(0));
    expect(graph(0)).not.toStrictEqual(graph(1));
    expect(graph(0)).toEqual(expect.objectContaining(graph(0)));
    expect(graph(0)).not.toEqual(expect.objectContaining(graph(1)));
  });
});

/**
 * The depth cap is only honest if it is reached before the native stack runs
 * out.  On macOS arm64 a cold `toStrictEqual` level costs ~1 KB of stack, so the
 * old cap of 1,000 levels overflowed V8's ~984 KB stack first: a value just
 * UNDER the cap threw "nested too deeply ... for the call stack".
 *
 * Each path runs in a fresh process, so the comparison code is cold (the
 * interpreter's frames are the largest), and with HALF of V8's default stack,
 * so the other half is left for whatever sits above the assertion.  If frames
 * grow (a new Node, another CPU) this fails, and the cap must come down.
 */
describe("the depth cap is reached before the native stack", () => {
  const HALF_STACK_KB = 492; // V8's default --stack-size is 984 KB on 64-bit.
  const CHILD = `
    const [path, dist, depth] = [process.argv[1], process.argv[2], Number(process.argv[3])];
    const { strictEquals } = await import(dist + "strict_equal.js");
    const { equalsDeep, asymmetric } = await import(dist + "equality.js");
    const chain = (n, end = null) => { let x = end; for (let i = 0; i < n; i++) x = { node: x }; return x; };
    const sets = (n, end = 1) => { let x = end; for (let i = 0; i < n; i++) x = new Set([x]); return x; };
    const maps = (n, end = 1) => { let x = end; for (let i = 0; i < n; i++) x = new Map([[1, x]]); return x; };
    const compare = {
      strict: (n) => strictEquals(chain(n), chain(n)),
      loose: (n) => equalsDeep(chain(n, 1), chain(n, asymmetric.any(Number)), false),
      subset: (n) => equalsDeep(chain(n, 1), chain(n, 1), true),
      strictSet: (n) => strictEquals(sets(Math.floor(n / 2)), sets(Math.floor(n / 2))),
      looseMap: (n) => equalsDeep(maps(Math.floor(n / 2)), maps(Math.floor(n / 2), asymmetric.any(Number)), false),
    }[path];
    const outcome = (n) => { try { return String(compare(n)); } catch (e) { return e.message; } };
    // The first call is the cold one: just under the cap.  Then just over it.
    process.stdout.write(JSON.stringify([outcome(depth - 1), outcome(depth + 2)]));
  `;
  const run = (path: string, stackKb: number): [string, string] => {
    const dist = new URL("../dist/", import.meta.url).href;
    const child = spawnSync(
      process.execPath,
      [`--stack-size=${stackKb}`, "--input-type=module", "-e", CHILD, path, dist, String(MAX_COMPARE_DEPTH)],
      { encoding: "utf-8" },
    );
    expect([path, child.status, child.stderr]).toEqual([path, 0, ""]);
    return JSON.parse(child.stdout) as [string, string];
  };

  for (const path of ["strict", "loose", "subset", "strictSet", "looseMap"]) {
    it(`${path}: just under the cap passes, just over it hits the cap, cold with half the stack`, () => {
      const [under, over] = run(path, HALF_STACK_KB);
      expect([path, under]).toEqual([path, "true"]);
      expect([path, over]).toEqual([path, expect.stringContaining(`nested more than ${MAX_COMPARE_DEPTH} levels`)]);
    });
  }

  it("negative control: with too little stack the same check sees the overflow", () => {
    // Proves the child really recurses and that its outcome would show a
    // stack overflow, so the passes above are not vacuous.
    const [under] = run("strict", 64);
    expect(under).toContain("for the call stack");
  });
});
