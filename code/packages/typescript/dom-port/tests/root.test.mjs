// Integrity: nothing may move the document's root element. A root moved under
// a detached element is retired with it, and the port is dead.
import { sameNodes } from "./same-nodes.mjs";
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomInputError, createDomBudget, createRecordingDom } from "../dist/index.js";

const hierarchy = (error) => error instanceof DomInputError && error.code === "hierarchy";

function world() {
  const { port, control } = createRecordingDom({ budget: createDomBudget() });
  const root = port.tree.documentRoot();
  const p = port.tree.create("p");
  port.tree.append(root, p);
  return { port, control, root, p, detached: port.tree.create("div") };
}

/** The root still has its child, still takes new ones, and is still the root. */
function assertRootWorks({ port, control, root, p }) {
  assert.equal(port.tree.documentRoot(), root);
  assert.equal(port.tree.parent(root), null);
  sameNodes(port.tree.children(root), [p]);
  port.tree.append(root, port.tree.create("span"));
  assert.match(control.outline(), /<span>/);
}

describe("CWE-664: the document root cannot be moved, so cannot be retired", () => {
  for (const [name, move] of [
    ["append", (w) => w.port.tree.append(w.detached, w.root)],
    ["replaceChildren", (w) => w.port.tree.replaceChildren(w.detached, [w.root])],
    ["replaceChildren with others", (w) => w.port.tree.replaceChildren(w.detached, [w.port.tree.create("i"), w.root])],
  ]) {
    it(`${name} refuses the root, and removing the target leaves it alive`, () => {
      const w = world();
      assert.throws(() => move(w), hierarchy);
      assert.deepEqual(w.port.tree.children(w.detached), []);
      w.port.tree.remove(w.detached);
      assertRootWorks(w);
    });
  }

  it("a shadow root cannot be moved either", () => {
    const w = world();
    const shadow = w.port.components.attachShadow(w.p);
    assert.throws(() => w.port.tree.append(w.detached, shadow), hierarchy);
    assert.throws(() => w.port.tree.replaceChildren(w.detached, [shadow]), hierarchy);
  });

  it("negative control: an ordinary element still moves, and is removed with its new parent", () => {
    const w = world();
    w.port.tree.append(w.detached, w.p);
    w.port.tree.replaceChildren(w.root, [w.p]);
    w.port.tree.replaceChildren(w.detached, [w.p]);
    w.port.tree.remove(w.detached);
    assert.deepEqual(w.port.tree.children(w.root), []);
  });
});
