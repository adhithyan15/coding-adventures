import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { OpenAddressingHashTable, ReentrantHashTableOperationError } from "../src/index.js";

const constantHash = (_key: unknown): number => 7;
const sameValueZero = (left: unknown, right: unknown): boolean =>
  left === right || (typeof left === "number" && typeof right === "number" && Number.isNaN(left) && Number.isNaN(right));
function table<K, V>(capacity = 8): OpenAddressingHashTable<K, V> {
  return new OpenAddressingHashTable<K, V>(constantHash, sameValueZero, capacity);
}
interface Command { readonly kind: "set" | "delete" | "get" | "clear"; readonly key?: number; readonly value?: number; }
const alphabet: readonly Command[] = [
  { kind: "set", key: 0, value: 1 }, { kind: "set", key: 0, value: 2 },
  { kind: "set", key: 1, value: 1 }, { kind: "delete", key: 0 },
  { kind: "delete", key: 1 }, { kind: "get", key: 0 }, { kind: "clear" },
];
function checkHistory(history: readonly Command[], capacity: number): void {
  const actual = table<number, number>(capacity);
  const model = new Map<number, number>();
  for (const command of history) {
    if (command.kind === "set") { actual.set(command.key!, command.value!); model.set(command.key!, command.value!); }
    else if (command.kind === "delete") expect(actual.delete(command.key!)).toBe(model.delete(command.key!));
    else if (command.kind === "get") expect(actual.get(command.key!)).toBe(model.get(command.key!));
    else { actual.clear(); model.clear(); }
    expect(actual.entries()).toEqual([...model.entries()]);
    expect(actual.size).toBe(model.size);
  }
}
function enumerateHistories(prefix: Command[], depth: number, capacity: number): number {
  checkHistory(prefix, capacity);
  if (depth === 0) return 1;
  let histories = 1;
  for (const command of alphabet) {
    prefix.push(command);
    histories += enumerateHistories(prefix, depth - 1, capacity);
    prefix.pop();
  }
  return histories;
}

describe("OpenAddressingHashTable", () => {
  it("resolves forced collisions through wraparound and tombstones", () => {
    const map = table<string, number>(4);
    map.set("a", 1).set("b", 2).set("c", 3);
    expect(map.delete("b")).toBe(true); expect(map.get("c")).toBe(3);
    map.set("c", 30);
    expect(map.entries()).toEqual([["a", 1], ["c", 30]]);
    map.set("d", 4);
    expect(map.entries()).toEqual([["a", 1], ["c", 30], ["d", 4]]);
    expect(map.delete("a")).toBe(true); expect(map.delete("c")).toBe(true); expect(map.delete("d")).toBe(true);
    expect(map.size).toBe(0);
  });
  it("updates equal keys without changing order and reinserts at the end", () => {
    const first = { id: 1, label: "first" }; const equal = { id: 1, label: "replacement" };
    const map = new OpenAddressingHashTable<typeof first, string>(constantHash, (a, b) => a.id === b.id, 8);
    map.set(first, "before").set({ id: 2, label: "other" }, "middle").set(equal, "after");
    expect(map.entries()[0][0]).toBe(first);
    expect(map.entries()).toEqual([[first, "after"], [{ id: 2, label: "other" }, "middle"]]);
    map.delete(equal); map.set(equal, "again"); expect(map.entries()[1][0]).toBe(equal);
  });
  it("grows at the live-load boundary and preserves order", () => {
    const map = table<number, number>(4); map.set(1, 10).set(2, 20);
    expect(map.capacity).toBe(4); map.set(3, 30); expect(map.capacity).toBe(8);
    expect(map.entries()).toEqual([[1, 10], [2, 20], [3, 30]]);
  });
  it("compacts tombstones, retains clear capacity, and distinguishes undefined", () => {
    const map = table<string, number | undefined>(8);
    map.set("a", undefined).set("b", 2).set("c", 3); map.delete("b"); map.delete("c");
    expect(map.has("a")).toBe(true); expect(map.get("a")).toBe(undefined); expect(map.has("missing")).toBe(false);
    expect(map.capacity).toBe(8); map.clear(); expect(map.size).toBe(0); expect(map.capacity).toBe(8);
  });
  it("snapshots all iterators and returns detached entry pairs", () => {
    const map = table<string, number>(); map.set("a", 1).set("b", 2);
    expect(Object.getOwnPropertyNames(map)).toEqual([]);
    const entries = map.entriesIterator(); const keys = map.keysIterator(); const values = map.valuesIterator();
    const copy = map.entries(); copy[0][1] = 99; map.delete("a"); map.set("c", 3);
    expect([...entries]).toEqual([["a", 1], ["b", 2]]); expect([...keys]).toEqual(["a", "b"]);
    expect([...values]).toEqual([1, 2]); expect([...map]).toEqual([["b", 2], ["c", 3]]);
  });
  it("handles SameValueZero and identity adapters", () => {
    const objectA = { same: true }; const objectB = { same: true };
    const symbolA = Symbol("same"); const symbolB = Symbol("same");
    const map = table<unknown, string>();
    map.set(Number.NaN, "nan").set(-0, "zero").set(symbolA, "symbol").set(objectA, "object");
    expect(map.get(Number.NaN)).toBe("nan"); expect(map.get(+0)).toBe("zero");
    expect(map.has(symbolB)).toBe(false); expect(map.has(objectB)).toBe(false); expect(map.has("missing")).toBe(false);
  });
  it("leaves contents unchanged on invalid callbacks and capacities", () => {
    const badHash = new OpenAddressingHashTable<string, number>(() => -1, () => true);
    expect(() => badHash.set("x", 1)).toThrow("hash must return a uint32 integer"); expect(badHash.size).toBe(0);
    const badEquals = new OpenAddressingHashTable<string, number>(constantHash, () => 1 as unknown as boolean);
    badEquals.set("a", 1); expect(() => badEquals.set("b", 2)).toThrow("equals must return a boolean");
    expect(badEquals.entries()).toEqual([["a", 1]]);
    expect(() => table<string, number>(0)).toThrow("capacity must be an integer");
    expect(() => table<string, number>((1 << 20) + 1)).toThrow("capacity must be an integer");
    const throws = new OpenAddressingHashTable<number, number>(() => { throw new Error("hash error"); }, sameValueZero);
    expect(() => throws.set(1, 1)).toThrow("hash error");
  });
  it("rejects reentrant callback operations without changing resident entries", () => {
    let map!: OpenAddressingHashTable<string, number>;
    map = new OpenAddressingHashTable<string, number>(constantHash, (left, right) => {
      if (left === "resident" && right === "resident") map.clear();
      return left === right;
    });
    map.set("resident", 1);
    expect(() => map.set("resident", 2)).toThrow(ReentrantHashTableOperationError);
    expect(map.entries()).toEqual([["resident", 1]]);

    const nestedErrors: unknown[] = [];
    map = new OpenAddressingHashTable<string, number>(constantHash, (left, right) => {
      if (left === "resident" && right === "resident") {
        for (const operation of [
          () => map.clear(),
          () => map.set("nested", 3),
          () => map.delete("resident"),
          () => map.get("resident"),
        ]) {
          try { operation(); } catch (error) { nestedErrors.push(error); }
        }
      }
      return left === right;
    });
    map.set("resident", 1);
    map.set("resident", 2);
    expect(nestedErrors).toHaveLength(4);
    expect(nestedErrors.every((error) => error instanceof ReentrantHashTableOperationError)).toBe(true);
    expect(map.entries()).toEqual([["resident", 2]]);
  });

  it("rejects a reentrant mutation from the hash callback", () => {
    let map!: OpenAddressingHashTable<string, number>;
    let armed = false;
    map = new OpenAddressingHashTable<string, number>((key) => {
      if (armed) map.clear();
      return key.length;
    }, (left, right) => left === right);
    map.set("keep", 1);
    armed = true;
    expect(() => map.set("next", 2)).toThrow(ReentrantHashTableOperationError);
    armed = false;
    expect(map.entries()).toEqual([["keep", 1]]);
  });

  it("restores callback state after an equality adapter throws", () => {
    let shouldThrow = false;
    const map = new OpenAddressingHashTable<string, number>(
      constantHash,
      (left, right) => {
        if (shouldThrow) throw new Error("equality adapter failed");
        return left === right;
      },
      4,
    );
    map.set("resident", 1);
    shouldThrow = true;
    expect(() => map.set("next", 2)).toThrow("equality adapter failed");
    expect(map.entries()).toEqual([["resident", 1]]);
    shouldThrow = false;
    map.set("next", 2);
    expect(map.entries()).toEqual([["resident", 1], ["next", 2]]);
  });

  it("matches an independent Map model for every short history prefix", () => {
    expect(enumerateHistories([], 4, 2)).toBe(2_801);
    expect(enumerateHistories([], 4, 4)).toBe(2_801);
  });
  it("replays seeded bytes and detects a negative control", () => {
    const map = table<number, number>(3); const model = new Map<number, number>(); let state = 0x5eed1234;
    for (let index = 0; index < 2048; index += 1) {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0; const byte = state >>> 24; const key = (byte >>> 2) % 8;
      switch (byte & 3) {
        case 0: map.set(key, byte); model.set(key, byte); break;
        case 1: expect(map.delete(key)).toBe(model.delete(key)); break;
        case 2: expect(map.get(key)).toBe(model.get(key)); break;
        case 3: map.clear(); model.clear(); break;
      }
      expect(map.entries()).toEqual([...model.entries()]);
    }
    const faulty = new OpenAddressingHashTable<number, number>(constantHash, () => true);
    faulty.set(0, 1).set(1, 2); expect(faulty.entries()).not.toEqual([[0, 1], [1, 2]]);
  });
});
