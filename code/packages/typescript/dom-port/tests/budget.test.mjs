// Budgets (BR04 §5.2): creation, attenuation, and byte counting.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DEFAULT_DOM_BUDGET,
  DomInputError,
  attenuateBudget,
  createDomBudget,
  utf8LengthUpTo,
} from "../dist/index.js";

describe("createDomBudget", () => {
  it("returns the documented defaults, frozen", () => {
    const budget = createDomBudget();
    assert.deepEqual({ ...budget }, { ...DEFAULT_DOM_BUDGET });
    assert.equal(budget.maxDepth, 512);
    assert.equal(budget.maxNodes, 100_000);
    assert.ok(Object.isFrozen(budget));
    assert.ok(Object.isFrozen(DEFAULT_DOM_BUDGET));
    assert.throws(() => {
      "use strict";
      budget.maxDepth = 1e9;
    }, TypeError);
  });

  it("applies overrides", () => {
    assert.equal(createDomBudget({ maxNodes: 7 }).maxNodes, 7);
    assert.equal(createDomBudget({ maxNodes: 7 }).maxDepth, 512);
  });

  it("refuses unknown keys and non-positive or non-integer values (CWE-20)", () => {
    const refused = [
      [{ maxDeepth: 3 }, "budget-key"],
      [{ maxDepth: 0 }, "budget-value"],
      [{ maxDepth: -1 }, "budget-value"],
      [{ maxDepth: 1.5 }, "budget-value"],
      [{ maxDepth: Number.NaN }, "budget-value"],
      [{ maxDepth: Infinity }, "budget-value"],
      [{ maxDepth: "5" }, "budget-value"],
      [{ maxDepth: 2 ** 60 }, "budget-value"],
    ];
    for (const [overrides, code] of refused) {
      assert.throws(() => createDomBudget(overrides), (error) => error instanceof DomInputError && error.code === code);
    }
  });

  it("is not polluted by a __proto__ key (CWE-1321)", () => {
    const hostile = JSON.parse('{"__proto__": {"maxDepth": 1}}');
    assert.throws(() => createDomBudget(hostile), DomInputError);
    assert.equal({}.maxDepth, undefined);
  });
});

describe("attenuateBudget", () => {
  it("lowers limits and keeps the rest", () => {
    const base = createDomBudget();
    const lower = attenuateBudget(base, { maxDepth: 10 });
    assert.equal(lower.maxDepth, 10);
    assert.equal(lower.maxNodes, base.maxNodes);
    assert.ok(Object.isFrozen(lower));
  });

  it("allows an equal limit but never a wider one (rule 18)", () => {
    const base = createDomBudget({ maxDepth: 10 });
    assert.equal(attenuateBudget(base, { maxDepth: 10 }).maxDepth, 10);
    assert.throws(
      () => attenuateBudget(base, { maxDepth: 11 }),
      (error) => error instanceof DomInputError && error.code === "budget-widened",
    );
  });
});

describe("utf8LengthUpTo", () => {
  it("counts UTF-8 bytes per the table", () => {
    assert.equal(utf8LengthUpTo("", 100), 0);
    assert.equal(utf8LengthUpTo("abc", 100), 3);
    assert.equal(utf8LengthUpTo("é", 100), 2);
    assert.equal(utf8LengthUpTo("€", 100), 3);
    assert.equal(utf8LengthUpTo("😀", 100), 4);
    // Oracle check against the platform encoder, with a negative control.
    const sample = "a\u00e9\u20ac\u{1F600}\u07ff\u0800";
    assert.equal(utf8LengthUpTo(sample, 1000), new TextEncoder().encode(sample).length);
    assert.notEqual(utf8LengthUpTo(sample, 1000), sample.length);
  });

  it("counts a lone surrogate as the 3 bytes of U+FFFD (CWE-176)", () => {
    for (const lone of ["\ud800", "\udc00", "\ud800x", "x\udfff"]) {
      assert.equal(utf8LengthUpTo(lone, 100), new TextEncoder().encode(lone).length, JSON.stringify(lone));
    }
    // A high surrogate followed by a non-low surrogate is two lone units.
    assert.equal(utf8LengthUpTo("\ud800\ud800", 100), 6);
  });

  it("stops counting just past the limit, so huge input costs O(limit)", () => {
    const huge = "x".repeat(10_000_000);
    const counted = utf8LengthUpTo(huge, 10);
    assert.ok(counted > 10 && counted <= 14, String(counted));
  });
});
