import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { DynamicArray } from "../src/index.js";

describe("DynamicArray operations", () => {
  it("appends, reads, writes, pops, and reports length and capacity", () => {
    const values = new DynamicArray<number>({ initialCapacity: 1, maxCapacity: 8 });
    assert.equal(values.length, 0);
    assert.equal(values.len(), 0);
    assert.equal(values.capacity, 1);
    values.append(10);
    values.append(20);
    assert.equal(values.length, 2);
    assert.equal(values.get(0), 10);
    assert.equal(values.get(1), 20);
    assert.ok(values.capacity >= 2);
    values.set(1, 21);
    assert.equal(values.pop(), 21);
    assert.deepEqual(values.toArray(), [10]);
  });

  it("inserts and removes at the beginning, middle, and end", () => {
    const values = new DynamicArray<number>();
    values.append(2);
    values.append(4);
    values.insert(0, 1);
    values.insert(2, 3);
    values.insert(values.length, 5);
    assert.deepEqual(values.toArray(), [1, 2, 3, 4, 5]);
    assert.equal(values.remove(0), 1);
    assert.equal(values.remove(1), 3);
    assert.equal(values.remove(values.length - 1), 5);
    assert.deepEqual([...values], [2, 4]);
  });

  it("keeps backing storage out of the public object surface", () => {
    const values = new DynamicArray<number>();
    values.append(1);
    assert.deepEqual(Object.keys(values), []);
  });

  it("preserves undefined values as ordinary elements", () => {
    const values = new DynamicArray<number | undefined>();
    values.append(undefined);
    values.append(3);
    assert.equal(values.get(0), undefined);
    assert.equal(values.remove(0), undefined);
    assert.deepEqual(values.toArray(), [3]);
  });

  it("keeps capacity on clear and snapshots iterators at acquisition", () => {
    const values = new DynamicArray<number>({ initialCapacity: 2, maxCapacity: 8 });
    values.append(1);
    values.append(2);
    const iterator = values[Symbol.iterator]();
    values.set(0, 9);
    values.append(3);
    const snapshot: number[] = [];
    for (let item = iterator.next(); !item.done; item = iterator.next()) snapshot.push(item.value);
    assert.deepEqual(snapshot, [1, 2]);
    const capacity = values.capacity;
    values.clear();
    assert.equal(values.length, 0);
    assert.equal(values.capacity, capacity);
    assert.deepEqual([...values], []);
  });

  it("checks constructor capacity arguments", () => {
    assert.throws(() => new DynamicArray({ initialCapacity: -1 }), RangeError);
    assert.throws(() => new DynamicArray({ initialCapacity: 1.5 }), RangeError);
    assert.throws(() => new DynamicArray({ maxCapacity: Number.NaN }), RangeError);
    assert.throws(() => new DynamicArray({ initialCapacity: 3, maxCapacity: 2 }), RangeError);
    assert.throws(() => new DynamicArray({ maxCapacity: 0x1_0000_0000 }), RangeError);
  });

  it("accepts the native array limit without reserving it and handles zero capacity", () => {
    const bounded = new DynamicArray<number>({ maxCapacity: 0xffff_ffff });
    assert.equal(bounded.capacity, 0);
    bounded.append(7);
    assert.equal(bounded.capacity, 1);

    const zero = new DynamicArray<number>({ maxCapacity: 0 });
    assert.throws(() => zero.append(1), RangeError);
    assert.equal(zero.length, 0);
    assert.equal(zero.capacity, 0);
  });

  it("checks element and insertion indexes without changing state", () => {
    const values = new DynamicArray<number>({ initialCapacity: 2, maxCapacity: 2 });
    values.append(4);
    for (const index of [-1, 1, 0.5, Number.NaN, Number.POSITIVE_INFINITY]) {
      assert.throws(() => values.get(index), RangeError);
      assert.throws(() => values.set(index, 5), RangeError);
      assert.throws(() => values.remove(index), RangeError);
    }
    for (const index of [-1, 2, 0.5, Number.NaN]) {
      assert.throws(() => values.insert(index, 5), RangeError);
    }
    assert.deepEqual(values.toArray(), [4]);
  });

  it("fails capacity growth atomically at the configured bound", () => {
    const values = new DynamicArray<number>({ initialCapacity: 1, maxCapacity: 2 });
    values.append(1);
    values.append(2);
    const prior = values.toArray();
    const priorCapacity = values.capacity;
    assert.throws(() => values.append(3), RangeError);
    assert.throws(() => values.insert(1, 9), RangeError);
    assert.deepEqual(values.toArray(), prior);
    assert.equal(values.capacity, priorCapacity);
  });

  it("throws on pop and remove from an empty array", () => {
    const values = new DynamicArray<number>();
    assert.throws(() => values.pop(), RangeError);
    assert.throws(() => values.remove(0), RangeError);
  });
});

type Action = "append0" | "append1" | "pop" | "set0" | "set1" | "insert0" | "insert1" | "insertEnd" | "remove0" | "remove1" | "clear";
const actions: readonly Action[] = [
  "append0", "append1", "pop", "set0", "set1", "insert0", "insert1", "insertEnd", "remove0", "remove1", "clear",
];

function assertModelHistory(history: readonly Action[], array = new DynamicArray<number>({ maxCapacity: 3 })): void {
  const model: number[] = [];
  const check = (step: number): void => {
    assert.deepEqual(array.toArray(), model, `model mismatch at operation ${step}`);
    assert.equal(array.length, model.length, `length mismatch at operation ${step}`);
    assert.ok(array.capacity >= array.length && array.capacity <= 3, `capacity mismatch at operation ${step}`);
  };

  for (let step = 0; step < history.length; step++) {
    const action = history[step];
    switch (action) {
      case "append0":
      case "append1": {
        const value = action === "append0" ? 0 : 1;
        if (model.length === 3) assert.throws(() => array.append(value), RangeError);
        else {
          array.append(value);
          model.push(value);
        }
        break;
      }
      case "pop":
        if (model.length === 0) assert.throws(() => array.pop(), RangeError);
        else assert.equal(array.pop(), model.pop());
        break;
      case "set0":
      case "set1": {
        const index = action === "set0" ? 0 : 1;
        const value = action === "set0" ? 0 : 1;
        if (index >= model.length) assert.throws(() => array.set(index, value), RangeError);
        else {
          array.set(index, value);
          model[index] = value;
        }
        break;
      }
      case "insert0":
      case "insert1":
      case "insertEnd": {
        const index = action === "insert0" ? 0 : action === "insert1" ? 1 : model.length;
        const value = action === "insert0" ? 0 : 1;
        if (index > model.length || model.length === 3) assert.throws(() => array.insert(index, value), RangeError);
        else {
          array.insert(index, value);
          model.splice(index, 0, value);
        }
        break;
      }
      case "remove0":
      case "remove1": {
        const index = action === "remove0" ? 0 : 1;
        if (index >= model.length) assert.throws(() => array.remove(index), RangeError);
        else assert.equal(array.remove(index), model.splice(index, 1)[0]);
        break;
      }
      case "clear":
        array.clear();
        model.length = 0;
        break;
    }
    check(step);
  }
}

describe("DynamicArray independent native-array model", () => {
  it("matches every action history through length four", () => {
    const visit = (history: Action[], remaining: number): void => {
      assertModelHistory(history);
      if (remaining === 0) return;
      for (const action of actions) visit([...history, action], remaining - 1);
    };
    visit([], 4);
  });

  it("replays seeded bounded histories", () => {
    let state = 0x51a7e;
    const next = (): number => {
      state = (Math.imul(state, 1_664_525) + 1_013_904_223) >>> 0;
      return state >>> 24;
    };
    for (let sample = 0; sample < 256; sample++) {
      const history = Array.from({ length: 24 + (next() % 40) }, () => actions[next() % actions.length]);
      assertModelHistory(history);
    }
  });

  it("replays a byte-addressable operation corpus with a faulty-adapter negative control", () => {
    let state = 0xd1a6_2026;
    const nextByte = (): number => {
      state = (Math.imul(state, 1_664_525) + 1_013_904_223) >>> 0;
      return state >>> 24;
    };
    const histories: Action[][] = [];
    for (let sample = 0; sample < 256; sample++) {
      const length = 8 + (nextByte() % 40);
      histories.push(Array.from({ length }, () => actions[nextByte() % actions.length]));
    }
    for (const history of histories) assertModelHistory(history);

    class FaultyInsertArray extends DynamicArray<number> {
      override insert(index: number, value: number): void {
        super.insert(index, value);
        super.append(99);
      }
    }
    assert.throws(() => assertModelHistory(["insert0"], new FaultyInsertArray({ maxCapacity: 3 })), /model mismatch/);
  });
});
