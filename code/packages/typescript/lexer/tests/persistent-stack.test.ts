/**
 * Tests for the persistent (structure-sharing) stack
 * ===================================================
 *
 * `PersistentStack` backs the lexer's group stack so that an F12 snapshot
 * can keep a reference to the stack instead of copying it. The properties
 * that matter:
 *
 *   1. Persistence. No operation changes an existing stack; each returns a
 *      new one (or the same one, when nothing changes).
 *   2. Sharing. A pushed stack's `below` IS the stack it was pushed on, and
 *      a pop hands that very stack back.
 *   3. The floor. The bottom entry is never popped: the stack is never
 *      empty, as the lexer's group stack never is.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";

import { PersistentStack } from "../src/persistent-stack.js";

describe("PersistentStack", () => {
  it("starts with one value", () => {
    const s = PersistentStack.of("default");
    expect(s.top).toBe("default");
    expect(s.length).toBe(1);
    expect(s.below).toBeNull();
    expect(s.toArray()).toEqual(["default"]);
  });

  it("pushes onto a shared stack without changing it", () => {
    const base = PersistentStack.of("a");
    const s2 = base.push("b");
    const s3 = s2.push("c");
    expect(s3.below).toBe(s2);
    expect(s2.below).toBe(base);
    expect(s3.top).toBe("c");
    expect(s3.length).toBe(3);
    expect(s3.toArray()).toEqual(["a", "b", "c"]);
    // The originals are untouched.
    expect(base.toArray()).toEqual(["a"]);
    expect(s2.toArray()).toEqual(["a", "b"]);
    // Two pushes on the same stack share everything below.
    const other = s2.push("d");
    expect(other.below).toBe(s3.below);
  });

  it("pops to the very stack underneath, and never below the floor", () => {
    const base = PersistentStack.of("a");
    const s2 = base.push("b");
    expect(s2.pop()).toBe(base);
    expect(base.pop()).toBe(base);
    expect(base.pop().length).toBe(1);
  });

  it("replaces the top, keeping what is below", () => {
    const base = PersistentStack.of("a");
    const s2 = base.push("b");
    const replaced = s2.withTop("c");
    expect(replaced).not.toBe(s2);
    expect(replaced.below).toBe(base);
    expect(replaced.length).toBe(2);
    expect(replaced.toArray()).toEqual(["a", "c"]);
    expect(s2.top).toBe("b");
    // Replacing with the same value allocates nothing.
    expect(s2.withTop("b")).toBe(s2);
    // At the floor, the replaced stack is a new single entry.
    const bottom = base.withTop("z");
    expect(bottom.below).toBeNull();
    expect(bottom.toArray()).toEqual(["z"]);
  });

  it("is frozen", () => {
    const s = PersistentStack.of("a").push("b");
    expect(Object.isFrozen(s)).toBe(true);
    expect(() => {
      (s as unknown as { top: string }).top = "x";
    }).toThrow(TypeError);
  });

  it("handles a deep stack without recursion", () => {
    let s = PersistentStack.of(0);
    for (let i = 1; i < 100_000; i++) s = s.push(i);
    expect(s.length).toBe(100_000);
    const values = s.toArray();
    expect(values[0]).toBe(0);
    expect(values[99_999]).toBe(99_999);
    for (let i = 1; i < 100_000; i++) s = s.pop();
    expect(s.length).toBe(1);
    expect(s.top).toBe(0);
  });
});
