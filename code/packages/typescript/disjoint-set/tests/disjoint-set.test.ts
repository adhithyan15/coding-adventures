import assert from "node:assert/strict";
import { test } from "node:test";
import { DisjointSet, UnknownElementError } from "../src/index.js";

function sameValueZero<T>(left: T, right: T): boolean {
  return (
    left === right ||
    (typeof left === "number" &&
      typeof right === "number" &&
      Number.isNaN(left) &&
      Number.isNaN(right))
  );
}

/** A deliberately simple model: each component is just a list of its members. */
class PartitionModel<T> {
  private readonly groups: T[][] = [];
  private readonly initialOrder: T[] = [];

  constructor(elements: Iterable<T>) {
    for (const element of elements) {
      if (this._groupIndex(element) === -1) {
        this.groups.push([element]);
        this.initialOrder.push(element);
      }
    }
  }

  /** Rebuild display order from original membership, not union/root order. */
  components(): T[][] {
    const ordered = new Map<number, T[]>();
    for (const element of this.initialOrder) {
      const index = this._groupIndexOrThrow(element);
      const group = ordered.get(index);
      if (group === undefined) ordered.set(index, [element]);
      else group.push(element);
    }
    return [...ordered.values()];
  }

  find(element: T): T {
    const group = this.groups[this._groupIndexOrThrow(element)]!;
    return group[0]!;
  }

  union(left: T, right: T): boolean {
    const leftIndex = this._groupIndexOrThrow(left);
    const rightIndex = this._groupIndexOrThrow(right);
    if (leftIndex === rightIndex) return false;
    this.groups[leftIndex]!.push(...this.groups[rightIndex]!);
    this.groups.splice(rightIndex, 1);
    return true;
  }

  connected(left: T, right: T): boolean {
    return this._groupIndexOrThrow(left) === this._groupIndexOrThrow(right);
  }

  componentCount(): number {
    return this.groups.length;
  }

  sizeOf(element: T): number {
    return this.groups[this._groupIndexOrThrow(element)]!.length;
  }

  private _groupIndex(element: T): number {
    return this.groups.findIndex((group) =>
      group.some((member) => sameValueZero(member, element)),
    );
  }

  private _groupIndexOrThrow(element: T): number {
    const index = this._groupIndex(element);
    if (index === -1) throw new Error("model: unknown element");
    return index;
  }
}

function assertStateMatches<T>(
  actual: DisjointSet<T>,
  model: PartitionModel<T>,
  elements: readonly T[],
): void {
  assert.equal(actual.componentCount(), model.componentCount());
  assertComponentsMatch(actual, model);
  for (const left of elements) {
    assert.equal(actual.sizeOf(left), model.sizeOf(left));
    const representative = actual.find(left);
    assert.ok(actual.connected(left, representative));
    for (const right of elements) {
      assert.equal(
        actual.connected(left, right),
        model.connected(left, right),
      );
    }
  }
}

function assertComponentsMatch<T>(
  actual: Pick<DisjointSet<T>, "componentsIterator">,
  model: PartitionModel<T>,
): void {
  assertObservedComponents(actual.componentsIterator(), model.components());
}

function assertObservedComponents<T>(
  snapshot: IterableIterator<readonly T[]>,
  expected: T[][],
): void {
  const observed = [...snapshot];
  assert.equal(observed.length, expected.length);
  for (let component = 0; component < expected.length; component += 1) {
    assert.equal(observed[component]!.length, expected[component]!.length);
    for (let member = 0; member < expected[component]!.length; member += 1) {
      assert.ok(sameValueZero(observed[component]![member]!, expected[component]![member]!));
    }
  }
}

function assertUnionMatches<T>(
  actual: Pick<DisjointSet<T>, "union">,
  model: PartitionModel<T>,
  left: T,
  right: T,
): void {
  assert.equal(actual.union(left, right), model.union(left, right));
}

test("empty and duplicate input establish the documented components", () => {
  const empty = new DisjointSet<number>([]);
  assert.equal(empty.componentCount(), 0);

  const values = ["same", "other", "same"];
  const actual = new DisjointSet(values);
  const model = new PartitionModel(values);
  assert.equal(actual.componentCount(), 2);
  assertUnionMatches(actual, model, "same", "same");
  assertUnionMatches(actual, model, "same", "other");
  assertUnionMatches(actual, model, "other", "same");
  assertStateMatches(actual, model, ["same", "other"]);
});

test("SameValueZero membership handles NaN, signed zero, undefined, and identity", () => {
  const firstObject = { label: "same shape" };
  const secondObject = { label: "same shape" };
  const values: unknown[] = [NaN, NaN, +0, -0, undefined, firstObject, firstObject, secondObject];
  const actual = new DisjointSet(values);
  const model = new PartitionModel(values);
  const unique = [NaN, +0, undefined, firstObject, secondObject];

  assert.equal(actual.componentCount(), 5);
  assert.equal(actual.union(NaN, NaN), false);
  assert.equal(actual.connected(+0, -0), true);
  assert.ok(Number.isNaN(actual.find(NaN)));
  assert.equal(actual.sizeOf(undefined), 1);
  assert.equal(actual.connected(firstObject, secondObject), false);
  assertStateMatches(actual, model, unique);

  actual.union(undefined, NaN);
  model.union(undefined, NaN);
  assertStateMatches(actual, model, unique);
});

test("unknown values raise the typed error and do not merge components", () => {
  const unknown = { id: "outside" };
  const actual = new DisjointSet<unknown>(["left", "right"]);
  assert.throws(() => actual.find(unknown), UnknownElementError);
  let captured: unknown;
  try {
    actual.find(unknown);
  } catch (error) {
    captured = error;
  }
  assert.ok(captured instanceof UnknownElementError);
  assert.equal(captured.element, unknown);

  assert.throws(() => actual.sizeOf(unknown), UnknownElementError);
  assert.throws(() => actual.connected("left", unknown), UnknownElementError);
  assert.throws(() => actual.union(unknown, "left"), UnknownElementError);
  assert.throws(() => actual.union("left", unknown), UnknownElementError);
  assert.equal(actual.componentCount(), 2);
  assert.equal(actual.connected("left", "right"), false);
});

test("union by size maintains sizes and successful merges exactly once", () => {
  const actual = new DisjointSet([1, 2, 3, 4, 5, 6, 7]);
  assert.equal(actual.union(1, 2), true);
  assert.equal(actual.union(3, 4), true);
  assert.equal(actual.union(1, 3), true);
  assert.equal(actual.sizeOf(2), 4);
  assert.equal(actual.sizeOf(4), 4);
  assert.equal(actual.union(2, 4), false);
  assert.equal(actual.union(5, 6), true);
  assert.equal(actual.union(5, 7), true);
  assert.equal(actual.union(1, 6), true);
  assert.equal(actual.sizeOf(7), 7);
  assert.equal(actual.componentCount(), 1);
});

test("exhaustive short union histories agree with a list-of-components model", () => {
  const elements = ["a", "b", "c"];
  const pairs: Array<[string, string]> = [
    ["a", "a"],
    ["a", "b"],
    ["a", "c"],
    ["b", "b"],
    ["b", "c"],
    ["c", "c"],
  ];

  for (let length = 0; length <= 4; length += 1) {
    const historyCount = pairs.length ** length;
    for (let encoded = 0; encoded < historyCount; encoded += 1) {
      const actual = new DisjointSet(elements);
      const model = new PartitionModel(elements);
      let digits = encoded;
      for (let step = 0; step < length; step += 1) {
        const pair = pairs[digits % pairs.length]!;
        digits = Math.floor(digits / pairs.length);
        assertUnionMatches(actual, model, pair[0], pair[1]);
        assertStateMatches(actual, model, elements);
      }
    }
  }
});

test("the model's negative control catches an always-merge implementation", () => {
  const elements = ["a", "b"];
  const model = new PartitionModel(elements);
  const broken = { union: (_left: string, _right: string) => true };
  assertUnionMatches(broken, model, "a", "b");
  assert.throws(
    () => assertUnionMatches(broken, model, "a", "b"),
    assert.AssertionError,
  );
});

test("seeded long operation replay agrees after every operation", () => {
  const objectOne = { id: 1 };
  const objectTwo = { id: 2 };
  const elements: unknown[] = ["zero", 1, 2, 3, NaN, undefined, +0, objectOne, objectTwo];
  const actual = new DisjointSet(elements);
  const model = new PartitionModel(elements);
  let state = 0x5eed1234;
  const random = (): number => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return state;
  };

  for (let step = 0; step < 5000; step += 1) {
    const checkSnapshot = step % 101 === 0;
    const snapshot = checkSnapshot ? actual.componentsIterator() : undefined;
    const expected = checkSnapshot ? model.components() : undefined;
    const left = elements[random() % elements.length]!;
    const right = elements[random() % elements.length]!;
    switch (random() % 4) {
      case 0:
      case 1:
        assert.equal(actual.union(left, right), model.union(left, right));
        break;
      case 2:
        assert.equal(actual.connected(left, right), model.connected(left, right));
        break;
      default:
        assert.equal(actual.sizeOf(left), model.sizeOf(left));
        assert.ok(sameValueZero(actual.find(right), model.find(right)) || actual.connected(right, model.find(right)));
        break;
    }
    if (checkSnapshot) {
      assertObservedComponents(snapshot!, expected!);
      assertStateMatches(actual, model, elements);
    }
  }
  assertStateMatches(actual, model, elements);
});

test("deterministic byte-driven fuzz sequences agree with the partition model", () => {
  const firstObject = { key: "first" };
  const secondObject = { key: "second" };
  const elements: unknown[] = [undefined, NaN, 0, -0, 1, "one", firstObject, secondObject];
  const actual = new DisjointSet(elements);
  const model = new PartitionModel(elements);
  const bytes = new Uint8Array(4096);
  let state = 0x0ddba11;
  for (let index = 0; index < bytes.length; index += 1) {
    state = (Math.imul(state, 1103515245) + 12345) >>> 0;
    bytes[index] = state >>> 24;
  }

  for (let index = 0; index + 2 < bytes.length; index += 3) {
    const checkSnapshot = index % 300 === 0;
    const snapshot = checkSnapshot ? actual.componentsIterator() : undefined;
    const expected = checkSnapshot ? model.components() : undefined;
    const left = elements[bytes[index + 1]! % elements.length]!;
    const right = elements[bytes[index + 2]! % elements.length]!;
    switch (bytes[index]! % 4) {
      case 0:
        assert.equal(actual.union(left, right), model.union(left, right));
        break;
      case 1:
        assert.equal(actual.connected(left, right), model.connected(left, right));
        break;
      case 2:
        assert.equal(actual.sizeOf(left), model.sizeOf(left));
        break;
      default:
        assert.ok(sameValueZero(actual.find(left), model.find(left)) || actual.connected(left, model.find(left)));
    }
    if (checkSnapshot) {
      assertObservedComponents(snapshot!, expected!);
      assertStateMatches(actual, model, elements);
    }
  }
  assertStateMatches(actual, model, elements);
});

test("componentsIterator captures a partition before its first pull", () => {
  const actual = new DisjointSet(["a", "b"]);
  const snapshot = actual.componentsIterator();
  actual.union("a", "b");
  assert.deepEqual(Array.from(snapshot), [["a"], ["b"]]);
  assert.deepEqual(Array.from(actual.componentsIterator()), [["a", "b"]]);
});

test("component snapshots retain first-member order and detached frozen groups", () => {
  const actual = new DisjointSet(["a", "b", "c", "d", "e"]);
  actual.union("d", "b");
  actual.union("e", "c");
  actual.union("d", "e");
  const snapshot = actual.componentsIterator();
  const first = snapshot.next().value!;
  assert.deepEqual(first, ["a"]);
  assert.ok(Object.isFrozen(first));
  actual.union("a", "d");
  assert.deepEqual([...snapshot], [["b", "c", "d", "e"]]);
  assert.deepEqual([...actual.componentsIterator()], [["a", "b", "c", "d", "e"]]);
  assert.throws(() => (first as string[]).push("x"), TypeError);
  assert.equal(actual.sizeOf("a"), 5);
});

test("component snapshots honor SameValueZero and object identity", () => {
  const first = { id: "same" };
  const second = { id: "same" };
  const symbol = Symbol("member");
  const input: unknown[] = [-0, +0, NaN, NaN, undefined, "", first, second, symbol];
  const actual = new DisjointSet(input);
  const model = new PartitionModel(input);
  actual.union(second, NaN);
  model.union(second, NaN);
  actual.union("", undefined);
  model.union("", undefined);
  assertComponentsMatch(actual, model);
  const components = [...actual.componentsIterator()];
  assert.equal(components.length, 5);
  assert.ok(Object.is(components[0]![0], +0));
  assert.ok(components.some((group) => group.includes(first) && !group.includes(second)));
  assert.ok(components.some((group) => group.includes(second) && group.some(Number.isNaN)));
  assert.ok(components.some((group) => group.includes(symbol)));
});

test("the component oracle rejects a fabricated wrong answer", () => {
  const model = new PartitionModel(["a", "b"]);
  const wrong = { componentsIterator: () => [["a", "b"]][Symbol.iterator]() };
  assert.throws(() => assertComponentsMatch(wrong, model), assert.AssertionError);
});
