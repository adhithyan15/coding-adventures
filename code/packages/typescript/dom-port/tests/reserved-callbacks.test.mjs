// CWE-460 / CWE-754: an operation that will call several `connected` callbacks
// takes its share of the call budget before it changes the tree. Otherwise a
// callback that does its own work can spend the rest, and a later `connected`
// is refused after the change: the tree is changed, the component never told.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomBudgetError, createDomBudget, createRecordingDom } from "../dist/index.js";

/** `x-a` makes `pings` calls of its own when connected; `x-b` just records. */
function world(maxCallbacksPerOperation, pings = 9) {
  const { port, control } = createRecordingDom({ budget: createDomBudget({ maxCallbacksPerOperation }) });
  const seen = [];
  port.events.listen("host", "ping", () => seen.push("ping"));
  const define = () => {
    port.components.define("x-a", {
      connected: () => {
        seen.push("a");
        for (let i = 0; i < pings; i++) port.events.dispatch("host", { type: "ping" });
      },
    });
    port.components.define("x-b", { connected: () => seen.push("b") });
  };
  const root = port.tree.documentRoot();
  const a = port.tree.create("x-a");
  const b = port.tree.create("x-b");
  return { port, control, root, a, b, seen, define };
}

const connected = (seen) => seen.filter((name) => name !== "ping");

/** Each way of connecting both, returning what the tree looks like if it did. */
const WAYS = {
  append: (w) => {
    w.define();
    const wrap = w.port.tree.create("div");
    w.port.tree.append(wrap, w.a);
    w.port.tree.append(wrap, w.b);
    return { act: () => w.port.tree.append(w.root, wrap), changed: () => w.port.tree.contains(w.root, wrap) };
  },
  replaceChildren: (w) => {
    w.define();
    const old = w.port.tree.create("p");
    w.port.tree.append(w.root, old);
    return {
      act: () => w.port.tree.replaceChildren(w.root, [w.a, w.b]),
      changed: () => w.port.tree.contains(w.root, w.b),
    };
  },
  define: (w) => {
    w.port.tree.append(w.root, w.a);
    w.port.tree.append(w.root, w.a);
    w.port.tree.append(w.root, w.b);
    return {
      // Only `x-a` elements are upgraded by defining `x-a`: use two of them.
      act: () => {
        w.port.tree.append(w.root, w.port.tree.create("x-a"));
        w.port.components.define("x-a", {
          connected: () => {
            w.seen.push("a");
            for (let i = 0; i < 9; i++) w.port.events.dispatch("host", { type: "ping" });
          },
        });
      },
      changed: () => w.seen.includes("a"),
    };
  },
};

describe("CWE-460: planned callbacks have their slots before the tree changes", () => {
  for (const way of ["append", "replaceChildren", "define"]) {
    it(`${way}: every planned callback runs, and nested work gets what is left`, () => {
      const w = world(10);
      const { act } = WAYS[way](w);
      act();
      const expected = way === "define" ? ["a", "a"] : ["a", "b"];
      assert.deepEqual(connected(w.seen), expected);
      assert.equal(w.seen.length, 10, "ten calls in all");
      assert.ok(w.control.errors.length > 0);
      assert.ok(w.control.errors.every((e) => e instanceof DomBudgetError));
    });

    it(`${way}: with too few slots for the planned callbacks, nothing changes`, () => {
      const w = world(1);
      const { act, changed } = WAYS[way](w);
      assert.throws(act, DomBudgetError);
      assert.equal(changed(), false);
      assert.deepEqual(connected(w.seen), []);
    });

    it(`${way}: negative control: with room for everything, everything runs`, () => {
      const w = world(100);
      WAYS[way](w).act();
      assert.equal(connected(w.seen).length, 2);
      assert.equal(w.seen.length, way === "define" ? 20 : 11);
      assert.deepEqual(w.control.errors, []);
    });
  }

  it("only the elements planned are called: one a callback adds is called once", () => {
    const { port } = createRecordingDom({ budget: createDomBudget() });
    const root = port.tree.documentRoot();
    const late = port.tree.create("x-late");
    const second = port.tree.create("div");
    let calls = 0;
    port.components.define("x-first", { connected: () => port.tree.append(second, late) });
    port.components.define("x-late", { connected: () => calls++ });
    const first = port.tree.create("x-first");
    port.tree.replaceChildren(root, [first, second]);
    assert.equal(calls, 1);
  });
});
