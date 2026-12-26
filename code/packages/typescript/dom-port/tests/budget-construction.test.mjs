// CWE-1284 / CWE-770: a port's limits come from a checked, private copy of
// the budget. A partial object, a NaN or a later write must not be able to
// switch a limit off.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DEFAULT_DOM_BUDGET,
  DomBudgetError,
  DomInputError,
  attenuateBudget,
  createDomBudget,
  createRecordingDom,
} from "../dist/index.js";

const without = (key) => {
  const copy = { ...DEFAULT_DOM_BUDGET };
  delete copy[key];
  return copy;
};

/** Every shape of budget that must not be trusted. */
const BAD = [
  ["missing", undefined],
  ["null", null],
  ["a number", 5],
  ["empty", {}],
  ["partial", { maxDepth: 512 }],
  ["one key missing", without("maxNodes")],
  ["inherited keys only", Object.create(DEFAULT_DOM_BUDGET)],
  ["an unknown key", { ...DEFAULT_DOM_BUDGET, maxNoodles: 1 }],
  ...[Number.NaN, Infinity, -Infinity, -1, 0, -0, 1.5, 2 ** 53, "1", undefined, null].map((value) => [
    `maxNodes ${String(value)}`,
    { ...DEFAULT_DOM_BUDGET, maxNodes: value },
  ]),
];

describe("CWE-1284: createRecordingDom checks its budget", () => {
  for (const [label, budget] of BAD) {
    it(`refuses a budget that is ${label}`, () => {
      assert.throws(() => createRecordingDom({ budget }), DomInputError);
    });
  }

  it("CWE-1284: refuses missing options", () => {
    assert.throws(() => createRecordingDom(), DomInputError);
    assert.throws(() => createRecordingDom(null), DomInputError);
  });

  it("CWE-770: a later write to the caller's object changes no limit", () => {
    const budget = { ...DEFAULT_DOM_BUDGET, maxNodes: 5 };
    const { port } = createRecordingDom({ budget });
    budget.maxNodes = 1e9;
    for (let i = 0; i < 3; i++) port.tree.create("p"); // the document and its root are two
    assert.throws(() => port.tree.create("p"), (e) => e instanceof DomBudgetError && e.max === 5);
  });

  it("CWE-367: each limit is read once, so a getter cannot answer twice", () => {
    let reads = 0;
    const budget = { ...DEFAULT_DOM_BUDGET };
    Object.defineProperty(budget, "maxNodes", { enumerable: true, get: () => (reads++ === 0 ? 3 : Number.NaN) });
    const { port } = createRecordingDom({ budget });
    port.tree.create("p");
    assert.throws(() => port.tree.create("p"), DomBudgetError);
    assert.equal(reads, 1);
  });

  it("negative control: a custom budget, hand written or made, is accepted and applied", () => {
    for (const budget of [{ ...DEFAULT_DOM_BUDGET, maxNodes: 3 }, createDomBudget({ maxNodes: 3 })]) {
      const { port } = createRecordingDom({ budget });
      port.tree.create("p");
      assert.throws(() => port.tree.create("p"), DomBudgetError);
    }
  });
});

describe("CWE-1284: maxLog is checked", () => {
  const budget = createDomBudget();
  for (const maxLog of [Number.NaN, Infinity, -1, 1.5, "10", null, 2 ** 53]) {
    it(`refuses maxLog ${String(maxLog)}`, () => {
      assert.throws(() => createRecordingDom({ budget, maxLog }), (e) => e instanceof DomInputError && e.code === "max-log");
    });
  }

  it("negative control: 0, a small number and the default are accepted", () => {
    for (const [maxLog, kept] of [[0, 0], [1, 1], [undefined, 3]]) {
      const { port, control } = createRecordingDom({ budget, maxLog });
      for (let i = 0; i < 3; i++) port.tree.documentRoot();
      assert.equal(control.calls.length, kept);
      assert.equal(control.droppedCalls, 3 - kept);
    }
  });
});

describe("CWE-1284: attenuateBudget checks its base", () => {
  for (const [label, base] of BAD) {
    it(`refuses a base that is ${label}`, () => {
      assert.throws(() => attenuateBudget(base, { maxDepth: 3 }), DomInputError);
    });
  }

  it("CWE-20: refuses changes that are not an object", () => {
    for (const changes of [null, 3, "maxDepth"]) {
      assert.throws(() => attenuateBudget(DEFAULT_DOM_BUDGET, changes), DomInputError);
      assert.throws(() => createDomBudget(changes), DomInputError);
    }
  });

  it("negative control: a good base is attenuated", () => {
    assert.equal(attenuateBudget({ ...DEFAULT_DOM_BUDGET }, { maxDepth: 3 }).maxDepth, 3);
  });
});
