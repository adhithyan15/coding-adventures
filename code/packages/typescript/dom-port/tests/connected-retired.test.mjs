// CWE-672: a node an earlier callback removed must not be called afterwards.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createDomBudget, createRecordingDom } from "../dist/index.js";

/** Two `x-a` elements in a holder; the first one's `connected` runs `act`. */
function run(how, act) {
  const { port, control } = createRecordingDom({ budget: createDomBudget() });
  const { tree } = port;
  const root = tree.documentRoot();
  const holder = tree.create("div");
  const first = tree.create("x-a");
  const second = tree.create("x-a");
  tree.append(holder, first);
  tree.append(holder, second);
  const called = [];
  const lifecycle = {
    connected(node) {
      called.push(node === first ? "first" : "second");
      if (node === first) act(tree, { root, holder, second });
    },
  };
  if (how === "append") {
    port.components.define("x-a", lifecycle);
    tree.append(root, holder);
  } else {
    tree.append(root, holder);
    port.components.define("x-a", lifecycle);
  }
  assert.deepEqual(control.errors, []);
  return called;
}

describe("CWE-672: connected skips nodes that are no longer there", () => {
  for (const how of ["append", "define"]) {
    it(`${how}: a sibling removed by an earlier callback is not called`, () => {
      assert.deepEqual(run(how, (tree, { second }) => tree.remove(second)), ["first"]);
    });

    it(`${how}: a sibling moved out of the document is not called`, () => {
      const act = (tree, { second }) => tree.append(tree.create("div"), second);
      assert.deepEqual(run(how, act), ["first"]);
    });

    it(`${how}: negative control: an untouched sibling is called once`, () => {
      assert.deepEqual(run(how, () => {}), ["first", "second"]);
    });
  }
});
