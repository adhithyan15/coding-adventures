// CWE-400 / CWE-834: a bound on depth is not a bound on work. A callback that
// makes two re-entrant changes each time doubles the calls at every level, so
// sixteen levels are 65,535 calls from one operation. The port also bounds the
// total.
import { sameNodes } from "./same-nodes.mjs";
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomBudgetError, createDomBudget, createRecordingDom } from "../dist/index.js";

function world(maxCallbacksPerOperation, maxLog) {
  const budget = createDomBudget(maxCallbacksPerOperation === undefined ? {} : { maxCallbacksPerOperation });
  const { port, control } = createRecordingDom({ budget, maxLog });
  return { port, control, root: port.tree.documentRoot() };
}

const spent = (error) => error instanceof DomBudgetError && error.limit === "maxCallbacksPerOperation";

/** A listener that dispatches twice more, and counts itself. */
function binary(w) {
  const count = { calls: 0 };
  w.port.events.listen(w.root, "go", () => {
    count.calls += 1;
    w.port.events.dispatch(w.root, { type: "go" });
    w.port.events.dispatch(w.root, { type: "go" });
  });
  return count;
}

describe("CWE-834: one operation makes a bounded number of calls", () => {
  it("binary fan-out through dispatch stops at the budget", () => {
    const w = world(100);
    const count = binary(w);
    w.port.events.dispatch(w.root, { type: "go" });
    assert.equal(count.calls, 100);
    assert.ok(w.control.errors.some(spent), "the refusal is the port's own");
  });

  it("the default budget is 10,000", () => {
    const w = world();
    const count = binary(w);
    w.port.events.dispatch(w.root, { type: "go" });
    assert.equal(count.calls, 10_000);
  });

  it("binary fan-out through attributeChanged stops at the budget, tree intact", () => {
    const w = world(50);
    let calls = 0;
    w.port.components.define("x-a", {
      observedAttributes: ["v"],
      attributeChanged: (host, _name, _old, value) => {
        calls += 1;
        w.port.attributes.set(host, "v", `${value}a`);
        w.port.attributes.set(host, "v", `${value}b`);
      },
    });
    const node = w.port.tree.create("x-a");
    w.port.tree.append(w.root, node);
    w.port.attributes.set(node, "v", "");
    assert.equal(calls, 50);
    assert.equal(w.port.tree.parent(node), w.root);
    sameNodes(w.port.tree.children(w.root), [node]);
  });

  it("binary fan-out through connected stops at the budget, and every node in the tree was connected", () => {
    const w = world(40);
    let calls = 0;
    w.port.components.define("x-b", {
      connected: () => {
        calls += 1;
        w.port.tree.append(w.root, w.port.tree.create("x-b"));
        w.port.tree.append(w.root, w.port.tree.create("x-b"));
      },
    });
    w.port.tree.append(w.root, w.port.tree.create("x-b"));
    assert.equal(calls, 40);
    assert.equal(w.port.tree.children(w.root).length, 40, "a refused append moved nothing");
  });

  it("an operation that needs more calls than are left is refused before it changes the tree", () => {
    const w = world(3);
    let calls = 0;
    w.port.components.define("x-c", { connected: () => calls++ });
    const holder = w.port.tree.create("div");
    const four = Array.from({ length: 4 }, () => w.port.tree.create("x-c"));
    for (const node of four) w.port.tree.append(holder, node);
    assert.throws(() => w.port.tree.append(w.root, holder), spent);
    assert.throws(() => w.port.tree.replaceChildren(w.root, four), spent);
    assert.deepEqual(w.port.tree.children(w.root), []);
    assert.equal(w.port.tree.children(holder).length, 4);
    assert.equal(calls, 0);
  });

  it("an upgrade that needs more calls than are left does not define the tag", () => {
    const w = world(3);
    for (let i = 0; i < 4; i++) w.port.tree.append(w.root, w.port.tree.create("x-d"));
    let calls = 0;
    assert.throws(() => w.port.components.define("x-d", { connected: () => calls++ }), spent);
    w.port.components.define("x-d", {}); // the name is still free
    assert.equal(calls, 0);
  });

  it("a dispatch that runs out part way throws to its caller", () => {
    const w = world(3);
    let calls = 0;
    for (let i = 0; i < 4; i++) w.port.events.listen(w.root, "go", () => calls++);
    assert.throws(() => w.port.events.dispatch(w.root, { type: "go" }), spent);
    assert.equal(calls, 3);
  });

  it("negative control: a wide dispatch at exactly the budget runs, again and again", () => {
    const w = world(64);
    let calls = 0;
    for (let i = 0; i < 64; i++) w.port.events.listen(w.root, "click", () => calls++);
    w.port.events.dispatch(w.root, { type: "click" });
    w.port.events.dispatch(w.root, { type: "click" });
    w.control.click(w.root);
    w.control.type(w.root, "v"); // dispatches `input`: no listeners
    assert.equal(calls, 192, "each outermost operation starts a fresh count");
    assert.deepEqual(w.control.errors, []);
  });

  it("the test side's own operations start a fresh count too", () => {
    const w = world(2);
    let calls = 0;
    w.port.events.listen(w.root, "input", () => calls++);
    w.port.events.listen(w.root, "input", () => calls++);
    w.control.type(w.root, "a");
    w.control.type(w.root, "b");
    assert.equal(calls, 4);
  });

  it("nested operations share the count of the outermost one", () => {
    const w = world(5);
    let inner = 0;
    w.port.events.listen(w.root, "inner", () => inner++);
    w.port.events.listen(w.root, "outer", () => {
      for (let i = 0; i < 10; i++) w.port.events.dispatch(w.root, { type: "inner" });
    });
    w.port.events.dispatch(w.root, { type: "outer" });
    assert.equal(inner, 4, "one call for the outer listener, four left");
  });
});
