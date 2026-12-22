// CWE-367 / CWE-20: the event init is the caller's object. It is read once,
// checked, and copied before any listener runs: a getter cannot run again on
// each node of the path, answer differently, or change the tree mid-walk.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomHandleError, DomInputError, createDomBudget, createRecordingDom } from "../dist/index.js";

const FIELDS = [
  "type", "bubbles", "composed", "key", "ctrlKey", "metaKey", "shiftKey",
  "altKey", "isComposing", "button", "pointerId", "clientX", "clientY", "detail",
];
const VALUES = {
  type: "go", bubbles: true, composed: true, key: "k", ctrlKey: true, metaKey: true,
  shiftKey: true, altKey: true, isComposing: true, button: 1, pointerId: 2,
  clientX: 3, clientY: 4, detail: "d",
};

/** A chain of `length` divs under the root, every node and the host listening. */
function chain(length = 20) {
  const { port, control } = createRecordingDom({ budget: createDomBudget() });
  let node = port.tree.documentRoot();
  const seen = [];
  for (let i = 0; i < length; i++) {
    const child = port.tree.create("div");
    port.tree.append(node, child);
    port.events.listen(child, "go", (event) => seen.push(event));
    node = child;
  }
  return { port, control, bottom: node, seen };
}

/** An init whose every field is a getter that counts its reads. */
function counting(values = VALUES) {
  const reads = Object.fromEntries(FIELDS.map((field) => [field, 0]));
  const init = {};
  for (const field of FIELDS) {
    Object.defineProperty(init, field, {
      get: () => {
        reads[field] += 1;
        return values[field];
      },
    });
  }
  return { init, reads };
}

describe("CWE-367: each init field is read once", () => {
  it("on a long bubbling path, and every node sees the same values", () => {
    const { port, bottom, seen } = chain();
    const { init, reads } = counting();
    port.events.dispatch(bottom, init);
    assert.deepEqual(reads, Object.fromEntries(FIELDS.map((field) => [field, 1])));
    assert.equal(seen.length, 20);
    for (const event of seen) {
      for (const field of FIELDS) assert.equal(event[field], VALUES[field], field);
    }
  });

  it("a getter that removes the target is seen before the target is resolved", () => {
    const { port, bottom, seen } = chain(2);
    const init = {
      type: "go",
      get bubbles() {
        port.tree.remove(bottom);
        return true;
      },
    };
    assert.throws(() => port.events.dispatch(bottom, init), DomHandleError);
    assert.equal(seen.length, 0);
  });
});

describe("CWE-20: each init field has one type", () => {
  const wrong = {
    bubbles: ["yes", 1, null], composed: ["yes", 0, null], key: [1, null, {}],
    ctrlKey: [1, "", null], metaKey: [1, null], shiftKey: [1, null], altKey: [1, null],
    isComposing: ["no", null], button: ["1", null, 1n, {}], pointerId: ["1", null],
    clientX: ["1", null], clientY: ["1", null],
  };
  for (const [field, values] of Object.entries(wrong)) {
    it(`refuses a wrong ${field} and calls no listener`, () => {
      const { port, bottom, seen } = chain(1);
      for (const value of values) {
        assert.throws(
          () => port.events.dispatch(bottom, { type: "go", [field]: value }),
          (error) => error instanceof DomInputError && error.code === "event-init",
          `${field}: ${String(value)}`,
        );
      }
      assert.equal(seen.length, 0);
    });
  }

  it("negative control: omitted and undefined fields take their defaults", () => {
    const { port, bottom, seen } = chain(1);
    port.events.dispatch(bottom, { type: "go", bubbles: undefined, key: undefined, detail: null });
    const [event] = seen;
    assert.deepEqual(
      [event.bubbles, event.composed, event.key, event.button, event.pointerId, event.clientX, event.detail],
      [false, false, "", 0, 0, 0, null],
    );
  });
});
