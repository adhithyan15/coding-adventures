import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { DoublyLinkedList, LinkedList, SinglyLinkedList } from "../src/index.js";

type ListFactory = { name: string; create: () => LinkedList<number> };
const implementations: readonly ListFactory[] = [
  { name: "singly", create: () => new SinglyLinkedList<number>() },
  { name: "doubly", create: () => new DoublyLinkedList<number>() },
];

for (const implementation of implementations) {
  describe(`${implementation.name} linked list`, () => {
    it("shares prepend, append, indexed insert, get, and set behavior", () => {
      const list = implementation.create();
      list.append(2);
      list.prepend(1);
      list.append(4);
      list.insert(2, 3);
      list.insert(list.length, 5);
      assert.equal(list.length, 5);
      assert.equal(list.len(), 5);
      assert.deepEqual([...list], [1, 2, 3, 4, 5]);
      assert.equal(list.get(2), 3);
      list.set(2, 30);
      assert.equal(list.get(2), 30);
    });

    it("removes front, middle, and back values and updates endpoints", () => {
      const list = implementation.create();
      for (const value of [1, 2, 3, 4]) list.append(value);
      assert.equal(list.remove(1), 2);
      assert.equal(list.popFront(), 1);
      assert.equal(list.popBack(), 4);
      assert.equal(list.remove(0), 3);
      assert.equal(list.length, 0);
      list.append(9);
      list.prepend(8);
      assert.deepEqual([...list], [8, 9]);
    });

    it("uses runtime-private endpoints and snapshots iterators at acquisition", () => {
      const list = implementation.create();
      list.append(1);
      list.append(2);
      assert.deepEqual(Object.keys(list), []);
      assert.equal("nodeAt" in list, false);
      assert.equal("unlink" in list, false);
      const iterator = list[Symbol.iterator]();
      list.set(0, 7);
      list.append(3);
      const snapshot: number[] = [];
      for (let next = iterator.next(); !next.done; next = iterator.next()) snapshot.push(next.value);
      assert.deepEqual(snapshot, [1, 2]);
      assert.deepEqual([...list], [7, 2, 3]);
    });

    it("checks indexes before changing values and throws on empty pops", () => {
      const list = implementation.create();
      list.append(4);
      for (const index of [-1, 1, 0.5, Number.NaN, Number.POSITIVE_INFINITY]) {
        assert.throws(() => list.get(index), RangeError);
        assert.throws(() => list.set(index, 5), RangeError);
        assert.throws(() => list.remove(index), RangeError);
      }
      for (const index of [-1, 2, 0.5, Number.NaN]) {
        assert.throws(() => list.insert(index, 6), RangeError);
      }
      assert.deepEqual([...list], [4]);
      list.clear();
      assert.throws(() => list.popFront(), RangeError);
      assert.throws(() => list.popBack(), RangeError);
      assert.throws(() => list.remove(0), RangeError);
    });

    it("clears and safely reuses an empty list", () => {
      const list = implementation.create();
      list.append(1);
      list.append(2);
      list.clear();
      assert.equal(list.length, 0);
      assert.deepEqual([...list], []);
      list.insert(0, 3);
      assert.deepEqual([...list], [3]);
    });
  });
}

type Action =
  | "append0" | "append1" | "prepend0" | "prepend1"
  | "insert0" | "insert1" | "insertEnd" | "remove0" | "remove1"
  | "popFront" | "popBack" | "set0" | "set1" | "clear";

const actions: readonly Action[] = [
  "append0", "append1", "prepend0", "prepend1", "insert0", "insert1", "insertEnd",
  "remove0", "remove1", "popFront", "popBack", "set0", "set1", "clear",
];

function assertModelHistory(history: readonly Action[], list: LinkedList<number>): void {
  const model: number[] = [];
  const check = (step: number): void => {
    assert.deepEqual([...list], model, `model mismatch at operation ${step}`);
    assert.equal(list.length, model.length, `length mismatch at operation ${step}`);
    assert.equal(list.len(), model.length, `len mismatch at operation ${step}`);
  };

  for (let step = 0; step < history.length; step++) {
    const action = history[step];
    switch (action) {
      case "append0":
      case "append1": {
        const value = action === "append0" ? 0 : 1;
        list.append(value);
        model.push(value);
        break;
      }
      case "prepend0":
      case "prepend1": {
        const value = action === "prepend0" ? 0 : 1;
        list.prepend(value);
        model.unshift(value);
        break;
      }
      case "insert0":
      case "insert1":
      case "insertEnd": {
        const index = action === "insert0" ? 0 : action === "insert1" ? 1 : model.length;
        const value = action === "insert0" ? 0 : 1;
        if (index > model.length) assert.throws(() => list.insert(index, value), RangeError);
        else {
          list.insert(index, value);
          model.splice(index, 0, value);
        }
        break;
      }
      case "remove0":
      case "remove1": {
        const index = action === "remove0" ? 0 : 1;
        if (index >= model.length) assert.throws(() => list.remove(index), RangeError);
        else assert.equal(list.remove(index), model.splice(index, 1)[0]);
        break;
      }
      case "popFront":
        if (model.length === 0) assert.throws(() => list.popFront(), RangeError);
        else assert.equal(list.popFront(), model.shift());
        break;
      case "popBack":
        if (model.length === 0) assert.throws(() => list.popBack(), RangeError);
        else assert.equal(list.popBack(), model.pop());
        break;
      case "set0":
      case "set1": {
        const index = action === "set0" ? 0 : 1;
        const value = action === "set0" ? 0 : 1;
        if (index >= model.length) assert.throws(() => list.set(index, value), RangeError);
        else {
          list.set(index, value);
          model[index] = value;
        }
        break;
      }
      case "clear":
        list.clear();
        model.length = 0;
        break;
    }
    check(step);
  }
}

describe("linked-list native-array model", () => {
  it("matches every history through four operations for both implementations", () => {
    const visit = (history: Action[], remaining: number): void => {
      for (const implementation of implementations) {
        assertModelHistory(history, implementation.create());
      }
      if (remaining === 0) return;
      for (const action of actions) visit([...history, action], remaining - 1);
    };
    visit([], 4);
  });

  it("replays seeded bounded histories", () => {
    let state = 0x11ed_2026;
    const next = (): number => {
      state = (Math.imul(state, 1_664_525) + 1_013_904_223) >>> 0;
      return state >>> 24;
    };
    for (let sample = 0; sample < 256; sample++) {
      const history = Array.from({ length: 24 + (next() % 40) }, () => actions[next() % actions.length]);
      for (const implementation of implementations) assertModelHistory(history, implementation.create());
    }
  });

  it("replays byte-addressable histories and rejects a faulty list adapter", () => {
    let state = 0x11ed_b17e;
    const nextByte = (): number => {
      state = (Math.imul(state, 1_664_525) + 1_013_904_223) >>> 0;
      return state >>> 24;
    };
    const histories: Action[][] = [];
    for (let sample = 0; sample < 256; sample++) {
      const length = 8 + (nextByte() % 40);
      histories.push(Array.from({ length }, () => actions[nextByte() % actions.length]));
    }
    for (const history of histories) {
      for (const implementation of implementations) assertModelHistory(history, implementation.create());
    }

    class FaultySinglyLinkedList extends SinglyLinkedList<number> {
      override append(value: number): void {
        super.append(value);
        super.append(value);
      }
    }
    assert.throws(
      () => assertModelHistory(["append0"], new FaultySinglyLinkedList()),
      /model mismatch/
    );
  });
});
