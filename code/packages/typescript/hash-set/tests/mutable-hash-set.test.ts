import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import {
  OpenAddressingHashSet,
  SeparateChainingHashSet,
} from "../src/index.js";

type MutableSet<T> = {
  readonly size: number;
  add(value: T): MutableSet<T>;
  has(value: T): boolean;
  delete(value: T): boolean;
  clear(): MutableSet<T>;
  toArray(): T[];
};
type Factory<T> = (
  hash: (value: T) => number,
  equals: (a: T, b: T) => boolean,
  capacity?: number,
) => MutableSet<T>;

const strategies: Array<[string, Factory<unknown>]> = [
  [
    "open addressing",
    (hash, equals, capacity) => new OpenAddressingHashSet(hash, equals, capacity),
  ],
  [
    "separate chaining",
    (hash, equals, capacity) => new SeparateChainingHashSet(hash, equals, capacity),
  ],
];

// SameValueZero is the familiar JavaScript membership relation; object and
// symbol values consequently compare by identity, while NaN equals itself.
const sameValueZero = <T>(left: T, right: T): boolean => left === right || (left !== left && right !== right);

for (const [strategy, create] of strategies) {
  describe(`MutableHashSet (${strategy})`, () => {
    it("keeps insertion order, ignores duplicates, and re-adds at the end", () => {
      const set = create(() => 0, sameValueZero, 2);
      expect(set.add("a")).toBe(set);
      set.add("b").add("a");
      set.add("c");
      expect(set.size).toBe(3);
      const snapshot = set.toArray();
      expect([...set]).toEqual(["a", "b", "c"]);
      expect(set.delete("a")).toBe(true);
      expect(set.delete("absent")).toBe(false);
      set.add("a");
      expect(set.toArray()).toEqual(["b", "c", "a"]);
      set.clear();
      expect(set.size).toBe(0);
      set.add("later");
      expect(snapshot).toEqual(["a", "b", "c"]);
    });

    it("uses the supplied relation for edge keys and supports undefined", () => {
      const objectKey = {};
      const otherObject = {};
      const symbol = Symbol("same");
      const set = create(() => 1, sameValueZero);
      set.add(Number.NaN).add(Number.NaN).add(0).add(-0).add(symbol).add(symbol).add(objectKey).add(objectKey).add(undefined);
      expect(set.size).toBe(5);
      expect(set.has(Number.NaN)).toBe(true);
      expect(set.has(-0)).toBe(true);
      expect(set.has(Symbol("same"))).toBe(false);
      expect(set.has(otherObject)).toBe(false);
      expect(set.has(undefined)).toBe(true);
      expect(set.delete(undefined)).toBe(true);
      expect(set.has(undefined)).toBe(false);
      const custom = create(
        (value) => ((value as { id: string }).id.toLowerCase().charCodeAt(0)),
        (left, right) => (left as { id: string }).id.toLowerCase() === (right as { id: string }).id.toLowerCase(),
      );
      const first = { id: "Ada", payload: 1 };
      const equivalent = { id: "ADA", payload: 2 };
      custom.add(first).add(equivalent);
      expect(custom.size).toBe(1);
      expect(custom.toArray()).toEqual([first]);
      expect(custom.has(equivalent)).toBe(true);
    });

    it("matches an independent ordered model over deterministic byte histories", () => {
      const hash = (value: number): number => value % 3;
      const equals = (left: number, right: number): boolean => left === right;
      const set = create(hash, equals);
      const model: number[] = [];
      const duplicateCountingModel: number[] = [];
      let negativeControlDisagreed = false;
      const bytes = Uint8Array.from({ length: 513 }, (_, i) => (i * 73 + (i >>> 1) * 19 + 11) & 255);

      for (const byte of bytes) {
        const key = byte & 15;
        switch (byte % 3) {
          case 0:
            set.add(key);
            if (!model.includes(key)) model.push(key);
            duplicateCountingModel.push(key);
            break;
          case 1: {
            const expected = model.includes(key);
            expect(set.delete(key)).toBe(expected);
            const index = model.indexOf(key);
            if (index >= 0) model.splice(index, 1);
            const duplicateIndex = duplicateCountingModel.indexOf(key);
            if (duplicateIndex >= 0) duplicateCountingModel.splice(duplicateIndex, 1);
            break;
          }
          default:
            expect(set.has(key)).toBe(model.includes(key));
        }
        expect(set.size).toBe(model.length);
        expect(set.toArray()).toEqual(model);
        const lengthsDiffer = duplicateCountingModel.length !== model.length;
        const valuesDiffer = duplicateCountingModel.some(
          (value, index) => value !== model[index],
        );
        if (lengthsDiffer || valuesDiffer) {
          negativeControlDisagreed = true;
        }
      }

      // The deliberate negative control counts duplicate adds as new entries.
      expect(negativeControlDisagreed).toBe(true);
    });

    it("matches the ordered model over all short add/delete/has histories", () => {
      const actions = [0, 1, 2, 3, 4, 5] as const;
      let historyCount = 0;
      const run = (history: number[]): void => {
        const set = create((value) => (value as number) % 2, (left, right) => left === right);
        const model: number[] = [];
        for (const action of history) {
          const key = action < 3 ? 0 : 1;
          const operation = action % 3;
          if (operation === 0) {
            set.add(key);
            if (!model.includes(key)) model.push(key);
          } else if (operation === 1) {
            const index = model.indexOf(key);
            expect(set.delete(key)).toBe(index >= 0);
            if (index >= 0) model.splice(index, 1);
          } else {
            expect(set.has(key)).toBe(model.includes(key));
          }
          expect(set.size).toBe(model.length);
          expect(set.toArray()).toEqual(model);
        }
        historyCount += 1;
      };
      const visit = (prefix: number[]): void => {
        run(prefix);
        if (prefix.length === 4) return;
        for (const action of actions) visit([...prefix, action]);
      };
      visit([]);
      expect(historyCount).toBe(1_555);
    });

    it("rejects callback reentrancy before mutation and resets its guard", () => {
      let reenterOnce = true;
      let set: MutableSet<number>;
      const hash = (): number => {
        if (reenterOnce) {
          reenterOnce = false;
          set.has(999);
        }
        return 0;
      };
      set = create(hash, (left, right) => left === right);
      expect(() => set.add(1)).toThrow();
      expect(set.size).toBe(0);
      expect(set.toArray()).toEqual([]);
      set.add(1);
      expect(set.has(1)).toBe(true);
      expect(set.toArray()).toEqual([1]);
    });

    it("validates capacity and propagates hash callback errors", () => {
      expect(() => create(() => 0, sameValueZero, 0)).toThrow(RangeError);
      const failure = new Error("hash failed");
      const set = create(() => { throw failure; }, sameValueZero);
      expect(() => set.add("x")).toThrow(failure);
      expect(set.size).toBe(0);
    });
  });
}
