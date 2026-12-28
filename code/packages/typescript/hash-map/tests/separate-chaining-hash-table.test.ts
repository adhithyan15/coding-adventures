import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { SeparateChainingHashTable } from "../src/index.js";

const constantHash = (_key: unknown): number => 7;
const sameValueZero = (left: unknown, right: unknown): boolean =>
  left === right || (typeof left === "number" && typeof right === "number" && Number.isNaN(left) && Number.isNaN(right));

function table<K, V>(capacity = 8): SeparateChainingHashTable<K, V> {
  return new SeparateChainingHashTable<K, V>(constantHash, sameValueZero, capacity);
}

interface Command {
  readonly kind: "set" | "delete" | "get" | "clear";
  readonly key?: number;
  readonly value?: number;
}

const alphabet: readonly Command[] = [
  { kind: "set", key: 0, value: 1 },
  { kind: "set", key: 0, value: 2 },
  { kind: "set", key: 1, value: 1 },
  { kind: "delete", key: 0 },
  { kind: "delete", key: 1 },
  { kind: "get", key: 0 },
  { kind: "clear" },
];

function checkHistory(history: readonly Command[], capacity: number): void {
  const actual = table<number, number>(capacity);
  const model = new Map<number, number>();
  for (const command of history) {
    if (command.kind === "set") {
      actual.set(command.key!, command.value!);
      model.set(command.key!, command.value!);
    } else if (command.kind === "delete") {
      expect(actual.delete(command.key!)).toBe(model.delete(command.key!));
    } else if (command.kind === "get") {
      expect(actual.get(command.key!)).toBe(model.get(command.key!));
    } else {
      actual.clear();
      model.clear();
    }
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

interface ObjectCommand {
  readonly kind: "set" | "delete" | "get";
  readonly id: number;
  readonly value?: string;
}

const objectAlphabet: readonly ObjectCommand[] = [
  { kind: "set", id: 0, value: "first" },
  { kind: "set", id: 0, value: "updated" },
  { kind: "set", id: 1, value: "other" },
  { kind: "delete", id: 0 },
  { kind: "get", id: 0 },
  { kind: "get", id: 1 },
];

function checkCustomEqualityHistory(history: readonly ObjectCommand[]): void {
  const actual = new SeparateChainingHashTable<{ id: number; label: string }, string>(
    (key) => key.id,
    (left, right) => left.id === right.id,
    2,
  );
  const expected = new Map<number, string>();
  for (const command of history) {
    const key = { id: command.id, label: `key-instance-${history.length}` };
    if (command.kind === "set") {
      actual.set(key, command.value!);
      expected.set(command.id, command.value!);
    } else if (command.kind === "delete") {
      expect(actual.delete(key)).toBe(expected.delete(command.id));
    } else {
      expect(actual.get(key)).toBe(expected.get(command.id));
    }
    expect(actual.entries().map(([entryKey, value]) => [entryKey.id, value])).toEqual([...expected.entries()]);
    expect(actual.size).toBe(expected.size);
  }
}

function enumerateCustomEqualityHistories(prefix: ObjectCommand[], depth: number): number {
  checkCustomEqualityHistory(prefix);
  if (depth === 0) return 1;
  let histories = 1;
  for (const command of objectAlphabet) {
    prefix.push(command);
    histories += enumerateCustomEqualityHistories(prefix, depth - 1);
    prefix.pop();
  }
  return histories;
}

describe("SeparateChainingHashTable", () => {
  it("scans forced collisions and removes chain head, middle, and tail", () => {
    const map = table<string, number>(8);
    map.set("head", 1).set("middle", 2).set("tail", 3);
    expect(map.get("middle")).toBe(2);
    expect(map.delete("head")).toBe(true);
    expect(map.delete("middle")).toBe(true);
    expect(map.delete("tail")).toBe(true);
    expect(map.size).toBe(0);
  });

  it("keeps insertion order and the first equal key when updating", () => {
    const first = { id: 1, label: "first" };
    const equal = { id: 1, label: "replacement" };
    const map = new SeparateChainingHashTable<typeof first, string>(
      constantHash,
      (a, b) => a.id === b.id,
      4,
    );
    map.set(first, "before").set({ id: 2, label: "other" }, "middle");
    map.set(equal, "after");
    expect(map.entries()[0][0]).toBe(first);
    expect(map.entries()).toEqual([[first, "after"], [{ id: 2, label: "other" }, "middle"]]);
    expect(map.keys()).toEqual([first, { id: 2, label: "other" }]);
    expect(map.values()).toEqual(["after", "middle"]);
    expect([...map.keysIterator()]).toEqual([first, { id: 2, label: "other" }]);
    expect([...map.valuesIterator()]).toEqual(["after", "middle"]);
    map.delete(equal);
    map.set(equal, "again");
    expect(map.entries()[1][0]).toBe(equal);
  });

  it("resizes at the 0.75 boundary and preserves all entries", () => {
    const map = table<number, number>(4);
    map.set(1, 10).set(2, 20).set(3, 30);
    expect(map.capacity).toBe(4);
    map.set(4, 40);
    expect(map.capacity).toBe(8);
    expect(map.entries()).toEqual([[1, 10], [2, 20], [3, 30], [4, 40]]);
  });

  it("caps growth at maximum from a non-power-of-two large initial capacity", () => {
    const initialCapacity = 600_001;
    const map = new SeparateChainingHashTable<number, number>(
      (key) => key,
      (left, right) => left === right,
      initialCapacity,
    );
    for (let key = 0; key < 450_001; key += 1) map.set(key, key * 2);
    expect(map.capacity).toBe(1 << 20);
    expect(map.size).toBe(450_001);
    expect(map.get(0)).toBe(0);
    expect(map.get(225_000)).toBe(450_000);
    expect(map.get(450_000)).toBe(900_000);
  });

  it("retains capacity on clear and distinguishes absent from stored undefined", () => {
    const map = table<string, undefined>(2);
    map.set("present", undefined);
    expect(map.has("present")).toBe(true);
    expect(map.get("present")).toBe(undefined);
    expect(map.has("absent")).toBe(false);
    map.clear();
    expect(map.size).toBe(0);
    expect(map.capacity).toBe(2);
  });

  it("snapshots iterators and detaches entry pairs", () => {
    const map = table<string, number>();
    map.set("a", 1).set("b", 2);
    expect(Object.getOwnPropertyNames(map)).toEqual([]);
    const iterator = map.entriesIterator();
    const entryArray = map.entries();
    entryArray[0][1] = 99;
    map.delete("a");
    map.set("c", 3);
    expect([...iterator]).toEqual([["a", 1], ["b", 2]]);
    expect([...map]).toEqual([["b", 2], ["c", 3]]);
  });

  it("honors SameValueZero and identity key adapters", () => {
    const objectA = { same: true };
    const objectB = { same: true };
    const symbolA = Symbol("same");
    const symbolB = Symbol("same");
    const map = table<unknown, string | undefined>();
    map.set(Number.NaN, "nan").set(-0, "zero").set(symbolA, "symbol-a").set(objectA, "object-a").set("undefined-value", undefined);
    expect(map.get(Number.NaN)).toBe("nan");
    expect(map.get(+0)).toBe("zero");
    expect(map.has(symbolB)).toBe(false);
    expect(map.has(objectB)).toBe(false);
    expect(map.get(symbolA)).toBe("symbol-a");
    expect(map.get(objectA)).toBe("object-a");
    expect(map.has("undefined-value")).toBe(true);
    expect(map.get("undefined-value")).toBe(undefined);
    expect(map.has("missing")).toBe(false);
  });

  it("detects a faulty equality adapter with the same history oracle", () => {
    const faulty = new SeparateChainingHashTable<number, number>(constantHash, () => true, 4);
    const independent = new Map<number, number>();
    faulty.set(0, 10);
    independent.set(0, 10);
    faulty.set(1, 20);
    independent.set(1, 20);
    expect(faulty.entries()).not.toEqual([...independent.entries()]);
    expect(faulty.size).not.toBe(independent.size);
  });

  it("checks callback results and capacity before changing state", () => {
    const map = new SeparateChainingHashTable<string, number>(constantHash, () => 1 as unknown as boolean, 2);
    map.set("a", 1);
    expect(() => map.set("b", 2)).toThrow("equals must return a boolean");
    expect(map.entries()).toEqual([["a", 1]]);

    const badHash = new SeparateChainingHashTable<string, number>(() => -1, () => true);
    expect(() => badHash.set("x", 1)).toThrow("hash must return a uint32 integer");
    expect(badHash.size).toBe(0);
    expect(() => table<string, number>(0)).toThrow("capacity must be an integer");
    expect(() => table<string, number>((1 << 20) + 1)).toThrow("capacity must be an integer");
  });

  it("rejects hash-callback reentry before mutation and resets the guard", () => {
    let map!: SeparateChainingHashTable<string, number>;
    let reenter = false;
    map = new SeparateChainingHashTable<string, number>(
      () => {
        if (reenter) void map.size;
        return 0;
      },
      (left, right) => left === right,
      4,
    );
    map.set("resident", 1);
    reenter = true;
    expect(() => map.set("new", 2)).toThrow("callbacks must not re-enter");
    expect(map.entries()).toEqual([["resident", 1]]);

    reenter = false;
    map.set("new", 2);
    expect(map.entries()).toEqual([["resident", 1], ["new", 2]]);
  });

  it("rejects equality-callback reentry without changing the resident value", () => {
    let map!: SeparateChainingHashTable<string, number>;
    let reenter = false;
    map = new SeparateChainingHashTable<string, number>(
      constantHash,
      (left, right) => {
        if (reenter) map.delete("resident");
        return left === right;
      },
      4,
    );
    map.set("resident", 1);
    reenter = true;
    expect(() => map.set("resident", 2)).toThrow("callbacks must not re-enter");
    expect(map.entries()).toEqual([["resident", 1]]);

    reenter = false;
    map.set("resident", 2);
    expect(map.entries()).toEqual([["resident", 2]]);
  });

  it("resets the callback guard after an adapter throws", () => {
    let shouldThrow = true;
    const map = new SeparateChainingHashTable<string, number>(
      () => {
        if (shouldThrow) throw new Error("adapter failure");
        return 0;
      },
      (left, right) => left === right,
      4,
    );
    expect(() => map.set("key", 1)).toThrow("adapter failure");
    expect(map.size).toBe(0);
    shouldThrow = false;
    map.set("key", 2);
    expect(map.entries()).toEqual([["key", 2]]);
  });

  it("models distinct object keys under custom equality against a normalized Map", () => {
    expect(enumerateCustomEqualityHistories([], 3)).toBe(259);
  });

  it("matches an independent Map model for every short history at two capacities", () => {
    expect(enumerateHistories([], 4, 2)).toBe(2_801);
    expect(enumerateHistories([], 4, 4)).toBe(2_801);
  });

  it("replays seeded bytes against an independent model", () => {
    const map = table<number, number>(3);
    const model = new Map<number, number>();
    let state = 0x5eed1234;
    for (let index = 0; index < 2048; index += 1) {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
      const byte = state >>> 24;
      const key = (byte >>> 2) % 8;
      switch (byte & 3) {
        case 0:
          map.set(key, byte);
          model.set(key, byte);
          break;
        case 1:
          expect(map.delete(key)).toBe(model.delete(key));
          break;
        case 2:
          expect(map.get(key)).toBe(model.get(key));
          break;
        case 3:
          map.clear();
          model.clear();
          break;
      }
      expect(map.entries()).toEqual([...model.entries()]);
    }
  });
});
