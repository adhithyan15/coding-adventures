import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { SkipList } from "../src/index.js";

describe("SkipList", () => {
  it("inserts, searches, and deletes in sorted order", () => {
    const list = new SkipList<number, string>();
    list.insert(20, "b");
    list.insert(10, "a");
    list.insert(30, "c");

    expect(list.toList()).toEqual([10, 20, 30]);
    expect(list.search(20)).toBe("b");
    expect(list.delete(20)).toBe(true);
    expect(list.search(20)).toBeUndefined();
    expect(list.toList()).toEqual([10, 30]);
  });

  it("computes rank and by-rank consistently", () => {
    const list = new SkipList<number, string>();
    for (const key of [50, 10, 30, 20]) {
      list.insert(key, String(key));
    }

    expect(list.rank(10)).toBe(0);
    expect(list.rank(20)).toBe(1);
    expect(list.byRank(2)).toBe(30);
    expect(list.byRank(10)).toBeUndefined();
  });

  it("returns bounded ranges", () => {
    const list = new SkipList<number, string>();
    for (const key of [10, 20, 30, 40, 50]) {
      list.insert(key, String(key));
    }

    expect(list.range(15, 45, true)).toEqual([
      [20, "20"],
      [30, "30"],
      [40, "40"],
    ]);
    expect(list.range(10, 40, false)).toEqual([
      [20, "20"],
      [30, "30"],
    ]);
  });

  it("supports custom comparators for composite keys", () => {
    const comparator = (
      left: readonly [number, string],
      right: readonly [number, string],
    ) => {
      if (left[0] !== right[0]) {
        return left[0] - right[0];
      }
      return left[1].localeCompare(right[1]);
    };

    const list = new SkipList<readonly [number, string], string>(comparator);
    list.insert([10, "b"], "b");
    list.insert([10, "a"], "a");
    list.insert([5, "z"], "z");

    expect(list.toList()).toEqual([
      [5, "z"],
      [10, "a"],
      [10, "b"],
    ]);
  });

  it("updates existing keys, handles missing deletes/ranks, and reports bounds", () => {
    const list = SkipList.withParams<number, string>(16, 0.25);
    expect(list.isEmpty()).toBe(true);
    expect(list.len()).toBe(0);
    expect(list.size()).toBe(0);
    expect(list.min()).toBeUndefined();
    expect(list.max()).toBeUndefined();
    expect(list.currentMax()).toBe(1);
    expect(list.maxLevel()).toBe(16);
    expect(list.probability()).toBe(0.25);
    expect(list.byRank(-1)).toBeUndefined();
    expect(list.rank(99)).toBeUndefined();
    expect(list.delete(99)).toBe(false);

    list.insert(10, "a");
    list.insert(20, "b");
    list.insert(10, "updated");
    expect(list.search(10)).toBe("updated");
    expect(list.contains(10)).toBe(true);
    expect(list.containsKey(20)).toBe(true);
    expect(list.contains(99)).toBe(false);
    expect(list.min()).toBe(10);
    expect(list.max()).toBe(20);
    expect(list.len()).toBe(2);
    expect(list.size()).toBe(2);
    expect(list.isEmpty()).toBe(false);
    expect(list.currentMax()).toBeGreaterThanOrEqual(1);
    expect(list.entriesList()).toEqual([
      [10, "updated"],
      [20, "b"],
    ]);
    expect(list.entries()).toEqual([
      [10, "updated"],
      [20, "b"],
    ]);
    expect(list.rangeQuery(5, 25, true)).toEqual([
      [10, "updated"],
      [20, "b"],
    ]);
    expect(list.range(25, 5, true)).toEqual([]);
    expect([...list.iter()]).toEqual([10, 20]);
  });

  it("constructs via newWithParams and normalizes invalid parameters", () => {
    const list = SkipList.newWithParams<number, number>(0, 2.0);
    expect(list.maxLevel()).toBe(1);
    expect(list.probability()).toBe(0.5);
    list.insert(1, 100);
    list.insert(2, 200);
    list.insert(3, 300);
    expect(list.currentMax()).toBe(1);

    const defaulted = new SkipList<number, number>(undefined, Number.NaN, Number.NaN);
    expect(defaulted.maxLevel()).toBe(32);
    expect(defaulted.probability()).toBe(0.5);
  });
});
