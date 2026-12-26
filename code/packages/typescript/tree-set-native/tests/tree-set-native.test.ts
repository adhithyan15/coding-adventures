import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { TreeSet, fromValues } from "../index.js";

describe("TreeSet native addon", () => {
  it("supports insertion and sorted iteration", () => {
    const set = new TreeSet([5, 1, 3, 3, 9]);
    set.add(7);

    expect(set.toSortedArray()).toEqual([1, 3, 5, 7, 9]);
    expect(set.size()).toBe(5);
    expect(set.contains(7)).toBe(true);
  });

  it("supports rank and range helpers", () => {
    const set = new TreeSet([10, 20, 30, 40]);

    expect(set.rank(25)).toBe(2);
    expect(set.byRank(0)).toBe(10);
    expect(set.kthSmallest(3)).toBe(30);
    expect(set.range(15, 35)).toEqual([20, 30]);
  });

  it("supports set algebra", () => {
    const left = new TreeSet([1, 2, 3, 5]);
    const right = new TreeSet([3, 4, 5, 6]);

    expect(left.union(right).toSortedArray()).toEqual([1, 2, 3, 4, 5, 6]);
    expect(left.intersection(right).toSortedArray()).toEqual([3, 5]);
    expect(left.difference(right).toSortedArray()).toEqual([1, 2]);
    expect(left.symmetricDifference(right).toSortedArray()).toEqual([1, 2, 4, 6]);
    expect(left.isSubset(left.union(right))).toBe(true);
    expect(left.isDisjoint(new TreeSet([8, 9]))).toBe(true);
  });

  it("supports comparison, iteration, and string helpers", () => {
    const set = new TreeSet([4, 2, 8]);

    expect(set.first()).toBe(2);
    expect(set.last()).toBe(8);
    expect(set.isSuperset(new TreeSet([2, 4]))).toBe(true);
    expect(set.equals(new TreeSet([2, 4, 8]))).toBe(true);
    expect([...set]).toEqual([2, 4, 8]);
    expect(set.toString()).toContain("TreeSet");
  });

  it("exposes the convenience constructor helper", () => {
    expect(fromValues([3, 1, 2]).toSortedArray()).toEqual([1, 2, 3]);
  });
});

// The wrapper offers two names for several operations (Set-like and
// ordered-set-like).  Each alias is one more line of JavaScript that can point
// at the wrong native method, so each one is exercised on its own.
describe("TreeSet native addon aliases and neighbours", () => {
  it("deletes through delete and discard and reports whether it removed", () => {
    const set = new TreeSet([1, 2, 3]);

    expect(set.delete(2)).toBe(true);
    expect(set.delete(2)).toBe(false);
    expect(set.discard(3)).toBe(true);
    expect(set.has(3)).toBe(false);
    expect(set.has(1)).toBe(true);
    expect(set.length).toBe(1);
  });

  it("reports emptiness and has no extremes when empty", () => {
    const empty = new TreeSet();

    expect(empty.isEmpty()).toBe(true);
    expect(empty.length).toBe(0);
    expect(empty.min()).toBeNull();
    expect(empty.max()).toBeNull();
    expect(new TreeSet([1]).isEmpty()).toBe(false);
  });

  it("finds the minimum, maximum, predecessor and successor", () => {
    const set = new TreeSet([8, 2, 4]);

    expect(set.min()).toBe(2);
    expect(set.max()).toBe(8);
    expect(set.predecessor(4)).toBe(2);
    expect(set.successor(4)).toBe(8);
    expect(set.predecessor(2)).toBeNull();
    expect(set.successor(8)).toBeNull();
  });
});
