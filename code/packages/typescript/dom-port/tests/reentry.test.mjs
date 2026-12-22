// CWE-674: callbacks that change the tree can call themselves. The port bounds
// how deep they nest, and refuses the operation that would go further before it
// changes anything.
import { sameNodes } from "./same-nodes.mjs";
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomBudgetError, createDomBudget, createRecordingDom } from "../dist/index.js";

function world(maxDispatchDepth) {
  const { port, control } = createRecordingDom({ budget: createDomBudget({ maxDispatchDepth }) });
  return { port, control, root: port.tree.documentRoot() };
}

/** Every recorded error is the port's own refusal, not the engine's. */
function assertRefused(control, count = 1) {
  assert.equal(control.errors.length, count);
  for (const error of control.errors) {
    assert.ok(error instanceof DomBudgetError && error.limit === "maxDispatchDepth", String(error));
  }
}

/** An `x-a` in the document whose `v` attribute is observed. */
function observed(w, attributeChanged, extra = {}) {
  w.port.components.define("x-a", { observedAttributes: ["v", "disabled"], attributeChanged, ...extra });
  const node = w.port.tree.create("x-a");
  w.port.tree.append(w.root, node);
  return node;
}

describe("CWE-674: attributeChanged re-entry is bounded", () => {
  it("a callback that sets its own attribute again is refused at the limit", () => {
    const w = world(4);
    const seen = [];
    const node = observed(w, (host, _name, _old, value) => {
      seen.push(value);
      w.port.attributes.set(host, "v", String(Number(value) + 1));
    });
    w.port.attributes.set(node, "v", "1");
    assert.deepEqual(seen, ["1", "2", "3", "4"]);
    assertRefused(w.control);
    assert.equal(w.port.attributes.get(node, "v"), "4", "the refused set changed nothing");
  });

  it("removal by the port and by a form write are bounded too, and change nothing when refused", () => {
    for (const [name, undo] of [
      ["v", (w, host) => w.port.attributes.remove(host, "v")],
      ["disabled", (w, host) => w.port.forms.write(host, "disabled", false)],
    ]) {
      const w = world(1);
      const node = observed(w, (host, _name, _old, value) => {
        if (value !== null) undo(w, host);
      });
      w.port.attributes.set(node, name, "");
      assertRefused(w.control);
      assert.equal(w.port.attributes.has(node, name), true);
    }
  });

  it("negative control: depth 2 runs to the end", () => {
    const w = world(2);
    const seen = [];
    const node = observed(w, (host, _name, _old, value) => {
      seen.push(value);
      if (value === "1") w.port.attributes.set(host, "v", "2");
      w.port.attributes.set(host, "other", "unobserved sets need no room");
    });
    w.port.attributes.set(node, "v", "1");
    assert.deepEqual(seen, ["1", "2"]);
    assert.deepEqual(w.control.errors, []);
  });
});

describe("CWE-674: connected re-entry is bounded", () => {
  it("a callback that appends its own kind is refused at the limit", () => {
    const w = world(4);
    let calls = 0;
    const spare = [];
    w.port.components.define("x-b", {
      connected: () => {
        calls += 1;
        const child = w.port.tree.create("x-b");
        spare.push(child);
        w.port.tree.append(w.root, child);
      },
    });
    w.port.tree.append(w.root, w.port.tree.create("x-b"));
    assert.equal(calls, 4);
    assertRefused(w.control);
    assert.equal(w.port.tree.children(w.root).length, 4, "the refused append moved nothing");
    assert.equal(w.port.tree.parent(spare.at(-1)), null);
  });

  it("replaceChildren from connected is refused before any child is retired", () => {
    const w = world(1);
    const holder = w.port.tree.create("div");
    const old = w.port.tree.create("p");
    w.port.tree.append(holder, old);
    w.port.tree.append(w.root, holder);
    w.port.components.define("x-b", {
      connected: () => w.port.tree.replaceChildren(holder, [w.port.tree.create("x-b")]),
    });
    w.port.tree.append(w.root, w.port.tree.create("x-b"));
    assertRefused(w.control);
    sameNodes(w.port.tree.children(holder), [old]);
  });

  it("an upgrade from inside a callback is refused, and the tag stays undefined", () => {
    const w = world(1);
    w.port.tree.append(w.root, w.port.tree.create("x-d"));
    let upgraded = 0;
    const later = { connected: () => upgraded++ };
    const node = observed(w, () => w.port.components.define("x-d", later));
    w.port.attributes.set(node, "v", "1");
    assertRefused(w.control);
    w.port.components.define("x-d", later); // outside the callback there is room
    assert.equal(upgraded, 1);
  });

  it("callbacks and dispatch share the one bound", () => {
    const w = world(3);
    let changes = 0;
    const node = observed(w, (host) => {
      changes += 1;
      w.port.events.dispatch(host, { type: "again" });
    });
    w.port.events.listen(node, "again", () => w.port.attributes.set(node, "v", String(changes)));
    w.port.attributes.set(node, "v", "0");
    assert.equal(changes, 2, "callback, listener, callback: three levels");
    assertRefused(w.control);
  });

  it("negative control: with no room, work that fires no callback is still allowed", () => {
    const w = world(1);
    w.port.components.define("x-quiet", {});
    const node = observed(w, () => {
      const div = w.port.tree.create("div");
      w.port.tree.append(w.root, div);
      w.port.tree.append(w.root, w.port.tree.create("x-quiet"));
      w.port.tree.replaceChildren(div, [w.port.tree.create("p")]);
      w.port.tree.append(w.port.tree.create("div"), w.port.tree.create("x-c")); // detached
    });
    w.port.components.define("x-c", { connected: () => assert.fail("never connected") });
    w.port.attributes.set(node, "v", "1");
    assert.deepEqual(w.control.errors, []);
  });
});
