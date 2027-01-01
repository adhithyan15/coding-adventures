import assert from "node:assert/strict";
import { test } from "node:test";
import { DisjointSet, UnknownElementError } from "../src/index.js";

function equal(left: unknown, right: unknown): boolean {
  return left === right || (typeof left === "number" && typeof right === "number" && Number.isNaN(left) && Number.isNaN(right));
}

class Model<T> {
  readonly order: T[] = [];
  readonly groups: T[][] = [];
  constructor(values: T[]) {
    for (const value of values) if (!this.groups.some((group) => group.some((v) => equal(v, value)))) {
      this.order.push(value);
      this.groups.push([value]);
    }
  }
  group(value: T): T[] {
    const group = this.groups.find((g) => g.some((v) => equal(v, value)));
    if (!group) throw new Error("model unknown");
    return group;
  }
  union(a: T, b: T): boolean {
    const left = this.group(a);
    const right = this.group(b);
    if (left === right) return false;
    left.push(...right);
    this.groups.splice(this.groups.indexOf(right), 1);
    return true;
  }
  members(value: T): T[] {
    const group = this.group(value);
    return this.order.filter((v) => group.some((member) => equal(member, v)));
  }
}

function compare<T>(actual: DisjointSet<T>, model: Model<T>, values: T[]): void {
  for (const value of values) {
    const got = actual.membersOf(value);
    const want = model.members(value);
    assert.ok(Object.isFrozen(got));
    assert.equal(got.length, want.length);
    got.forEach((member, i) => assert.ok(equal(member, want[i])));
  }
}

test("membersOf is a detached frozen constructor-ordered snapshot", () => {
  const first = { key: "same" }, second = { key: "same" }, symbol = Symbol("key");
  const values: unknown[] = [NaN, -0, undefined, "", symbol, first, second, NaN, +0];
  const actual = new DisjointSet(values), model = new Model(values);
  const missing = { key: "same" };
  assert.throws(() => actual.membersOf(missing), (error: unknown) =>
    error instanceof UnknownElementError && error.element === missing,
  );
  assert.throws(() => new DisjointSet<unknown>([]).membersOf(undefined), UnknownElementError);
  assert.ok(Object.is(actual.membersOf(-0)[0], +0));
  for (const [a, b] of [[second, first], [first, NaN], [undefined, symbol], [symbol, -0]] as const) {
    assert.equal(actual.union(a, b), model.union(a, b));
  }
  const before = actual.membersOf(second);
  const beforeExpected = model.members(second);
  compare(actual, model, values);
  assert.throws(() => (before as unknown[]).push("later"), TypeError);
  actual.union("", second); model.union("", second);
  assert.equal(before.length, beforeExpected.length);
  before.forEach((value, index) => assert.ok(equal(value, beforeExpected[index])));
  compare(actual, model, values);
});

test("seeded fresh partitions preserve snapshots across the next union", () => {
  const keys = [0, 1, 2, 3, 4, 5, 6, 7];
  for (let history = 0; history < 32; history++) {
    const actual = new DisjointSet(keys), model = new Model(keys);
    let state = history + 1;
    for (let step = 0; step < 128; step++) {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
      const a = keys[state % keys.length]!;
      state = (Math.imul(state, 22695477) + 1) >>> 0;
      const b = keys[state % keys.length]!;
      const before = actual.membersOf(a), expected = model.members(a);
      assert.equal(actual.union(a, b), model.union(a, b));
      assert.equal(before.length, expected.length);
      before.forEach((value, index) => assert.equal(value, expected[index]));
      if (step % 17 === 0) compare(actual, model, keys);
    }
  }
});

test("small histories and deterministic mutation replay match a separate partition model", () => {
  const values = ["a", "b", "c"];
  const pairs: Array<[string, string]> = [["a", "a"], ["a", "b"], ["a", "c"], ["b", "b"], ["b", "c"], ["c", "c"]];
  for (let length = 0; length <= 4; length++) for (let code = 0; code < pairs.length ** length; code++) {
    const actual = new DisjointSet(values), model = new Model(values);
    let digits = code;
    compare(actual, model, values);
    for (let step = 0; step < length; step++) {
      const [a, b] = pairs[digits % pairs.length]!;
      digits = Math.floor(digits / pairs.length);
      assert.equal(actual.union(a, b), model.union(a, b));
      compare(actual, model, values);
    }
  }
  const actual = new DisjointSet(values), model = new Model(values);
  let seed = 0x5eed1234;
  for (let step = 0; step < 5000; step++) {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    const [a, b] = pairs[seed % pairs.length]!;
    const before = actual.membersOf(a);
    assert.equal(actual.union(a, b), model.union(a, b));
    assert.ok(Object.isFrozen(before));
    if (step % 101 === 0) compare(actual, model, values);
  }
  compare(actual, model, values);
});

test("fabricated extra member is rejected", () => {
  const model = new Model(["a", "b"]);
  assert.throws(() => assert.deepEqual(["a", "b"], model.members("a")), assert.AssertionError);
});
