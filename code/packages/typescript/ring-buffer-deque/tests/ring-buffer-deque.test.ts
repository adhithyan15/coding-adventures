import assert from "node:assert/strict";
import test from "node:test";
import { RingBufferDeque } from "../src/index.js";

const actions = [
  "pushFrontA", "pushFrontB", "pushBackA", "pushBackB",
  "popFront", "popBack", "peekFront", "peekBack", "clear", "query",
] as const;
type Action = (typeof actions)[number];
interface DequeAdapter {
  pushFront(value: number): void;
  pushBack(value: number): void;
  popFront(): number;
  popBack(): number;
  peekFront(): number;
  peekBack(): number;
  clear(): void;
  len(): number;
  isEmpty(): boolean;
  toArray(): number[];
}

function performModel(values: number[], action: Action): { threw: boolean; result?: number } {
  switch (action) {
    case "pushFrontA": values.unshift(1); return { threw: false };
    case "pushFrontB": values.unshift(2); return { threw: false };
    case "pushBackA": values.push(1); return { threw: false };
    case "pushBackB": values.push(2); return { threw: false };
    case "popFront": return values.length === 0 ? { threw: true } : { threw: false, result: values.shift() };
    case "popBack": return values.length === 0 ? { threw: true } : { threw: false, result: values.pop() };
    case "peekFront": return values.length === 0 ? { threw: true } : { threw: false, result: values[0] };
    case "peekBack": return values.length === 0 ? { threw: true } : { threw: false, result: values.at(-1) };
    case "clear": values.length = 0; return { threw: false };
    case "query": return { threw: false, result: values.length };
  }
}

function applyDeque(deque: DequeAdapter, action: Action): number | undefined {
  switch (action) {
    case "pushFrontA": deque.pushFront(1); return;
    case "pushFrontB": deque.pushFront(2); return;
    case "pushBackA": deque.pushBack(1); return;
    case "pushBackB": deque.pushBack(2); return;
    case "popFront": return deque.popFront();
    case "popBack": return deque.popBack();
    case "peekFront": return deque.peekFront();
    case "peekBack": return deque.peekBack();
    case "clear": deque.clear(); return;
    case "query": return deque.len();
  }
}

function checkHistory(factory: () => DequeAdapter, history: readonly Action[]): boolean {
  const deque = factory();
  const expected: number[] = [];
  for (const action of history) {
    const modelResult = performModel(expected, action);
    let actualResult: number | undefined;
    let actualThrew = false;
    try {
      actualResult = applyDeque(deque, action);
    } catch (error) {
      actualThrew = error instanceof RangeError;
      if (!actualThrew) return false;
    }
    if (actualThrew !== modelResult.threw) return false;
    if (!modelResult.threw && action !== "clear" && actualResult !== modelResult.result) return false;
    if (deque.len() !== expected.length || deque.isEmpty() !== (expected.length === 0)) return false;
    if (deque.toArray().join(",") !== expected.join(",")) return false;
    if (expected.length > 0 && (deque.peekFront() !== expected[0] || deque.peekBack() !== expected.at(-1))) return false;
  }
  return true;
}

function enumerate(histories: Action[][], prefix: Action[], depth: number): void {
  histories.push([...prefix]);
  if (depth === 0) return;
  for (const action of actions) {
    prefix.push(action);
    enumerate(histories, prefix, depth - 1);
    prefix.pop();
  }
}

function xorshift(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state ^= state << 13;
    state ^= state >>> 17;
    state ^= state << 5;
    return state >>> 0;
  };
}

test("ring wraps at both ends, grows while wrapped, and preserves logical order", () => {
  const deque = new RingBufferDeque<number>({ initialCapacity: 4, maxCapacity: 8 });
  deque.pushBack(1); deque.pushBack(2); deque.pushBack(3); deque.pushBack(4);
  assert.equal(deque.popFront(), 1);
  assert.equal(deque.popFront(), 2);
  deque.pushBack(5); deque.pushBack(6);
  deque.pushFront(0);
  assert.deepEqual([...deque], [0, 3, 4, 5, 6]);
  assert.equal(deque.capacity, 8);
  deque.pushFront(-1);
  assert.deepEqual(deque.toArray(), [-1, 0, 3, 4, 5, 6]);
});

test("default zero capacity grows and undefined is a valid element", () => {
  const deque = new RingBufferDeque<undefined>();
  assert.equal(deque.capacity, 0);
  assert.equal(deque.length, 0);
  deque.pushBack(undefined);
  assert.equal(deque.capacity, 1);
  assert.equal(deque.isEmpty(), false);
  assert.equal(deque.length, 1);
  assert.equal(deque.peekFront(), undefined);
  assert.equal(deque.popBack(), undefined);
  assert.equal(deque.isEmpty(), true);
});

test("capacity is checked before mutation and clear retains allocation", () => {
  const deque = new RingBufferDeque<number>({ initialCapacity: 2, maxCapacity: 2 });
  deque.pushBack(10); deque.pushFront(9);
  assert.throws(() => deque.pushBack(11), RangeError);
  assert.deepEqual(deque.toArray(), [9, 10]);
  assert.equal(deque.capacity, 2);
  deque.clear();
  assert.equal(deque.capacity, 2);
  assert.equal(deque.len(), 0);
});

test("constructor rejects invalid capacity values without large allocation", () => {
  for (const invalid of [-1, 1.5, Number.NaN, Number.POSITIVE_INFINITY, Number.MAX_SAFE_INTEGER + 1, 0x1_0000_0000]) {
    assert.throws(() => new RingBufferDeque({ initialCapacity: invalid }), RangeError);
    assert.throws(() => new RingBufferDeque({ maxCapacity: invalid }), RangeError);
  }
  assert.throws(() => new RingBufferDeque({ initialCapacity: 3, maxCapacity: 2 }), RangeError);
  assert.doesNotThrow(() => new RingBufferDeque({ maxCapacity: 0xffff_ffff }));
});

test("empty pops and peeks throw without mutation", () => {
  const deque = new RingBufferDeque<number>();
  for (const operation of [() => deque.popFront(), () => deque.popBack(), () => deque.peekFront(), () => deque.peekBack()]) {
    assert.throws(operation, RangeError);
    assert.equal(deque.len(), 0);
  }
});

test("iterator is a shallow snapshot acquired at iterator creation", () => {
  const deque = new RingBufferDeque<{ value: number } | undefined>();
  const item = { value: 1 };
  deque.pushBack(item);
  deque.pushBack(undefined);
  const iterator = deque[Symbol.iterator]();
  deque.clear();
  deque.pushBack({ value: 2 });
  assert.equal(iterator.next().value, item);
  assert.equal(iterator.next().value, undefined);
  assert.equal(iterator.next().done, true);
  item.value = 3;
  assert.equal([...deque][0]?.value, 2);
});

test("all action histories through length four match an independent native-array model", () => {
  const histories: Action[][] = [];
  enumerate(histories, [], 4);
  assert.equal(histories.length, 11_111);
  for (const history of histories) {
    assert.equal(checkHistory(() => new RingBufferDeque(), history), true, `history ${history.join("/")}`);
  }
});

test("seeded and byte-addressable replay histories match native-array model", () => {
  const seeded = xorshift(0xdec0de31);
  for (let historyIndex = 0; historyIndex < 256; historyIndex++) {
    const length = 24 + (seeded() % 40);
    const history = Array.from({ length }, () => actions[seeded() % actions.length]!);
    assert.equal(checkHistory(() => new RingBufferDeque(), history), true, `seed 0xdec0de31 history ${historyIndex}`);
  }

  let byteState = 0xdec0b17e;
  for (let historyIndex = 0; historyIndex < 256; historyIndex++) {
    const length = 12 + (historyIndex % 36);
    const history: Action[] = [];
    for (let offset = 0; offset < length; offset++) {
      byteState = (Math.imul(byteState, 1664525) + 1013904223) >>> 0;
      const byte = (byteState >>> 24) & 0xff;
      history.push(actions[byte % actions.length]!);
    }
    assert.equal(checkHistory(() => new RingBufferDeque(), history), true, `byte seed 0xdec0b17e history ${historyIndex}`);
  }
});

test("faulty adapter is rejected by native-array model", () => {
  class FaultyDeque extends RingBufferDeque<number> {
    override pushBack(value: number): void {
      super.pushBack(value);
      super.pushBack(value);
    }
  }
  assert.equal(checkHistory(() => new FaultyDeque(), ["pushBackA"]), false);
});
