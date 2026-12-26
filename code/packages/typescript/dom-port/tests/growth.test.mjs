// CWE-770: nothing the code under test can call grows without a limit.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomBudgetError, createDomBudget, createRecordingDom } from "../dist/index.js";

function world(overrides, maxLog) {
  const { port, control } = createRecordingDom({ budget: createDomBudget(overrides), maxLog });
  return { port, control, root: port.tree.documentRoot() };
}

const over = (limit) => (error) => error instanceof DomBudgetError && error.limit === limit;

describe("CWE-770: the test-side logs are capped", () => {
  it("pointer captures stop at maxLog and the rest are counted", () => {
    const { port, control, root } = world({}, 3);
    for (let i = 0; i < 3; i++) port.geometry.capturePointer(root, i);
    assert.equal(control.captures.length, 3);
    assert.equal(control.droppedCaptures, 0, "negative control: exactly the cap is kept");
    port.geometry.capturePointer(root, 3);
    port.geometry.capturePointer(root, 4);
    assert.deepEqual(control.captures.map((c) => c.pointerId), [0, 1, 2]);
    assert.equal(control.droppedCaptures, 2);
  });

  it("listener errors stop at maxLog and the rest are counted", () => {
    const { port, control, root } = world({}, 2);
    let thrown = 0;
    port.events.listen(root, "go", () => {
      throw new Error(`boom ${++thrown}`);
    });
    port.events.dispatch(root, { type: "go" });
    port.events.dispatch(root, { type: "go" });
    assert.equal(control.errors.length, 2);
    assert.equal(control.droppedErrors, 0);
    port.events.dispatch(root, { type: "go" });
    assert.deepEqual(control.errors.map((e) => e.message), ["boom 1", "boom 2"]);
    assert.equal(control.droppedErrors, 1);
    assert.equal(thrown, 3, "a full log does not stop listeners running");
  });
});

describe("CWE-770: definitions and names are bounded", () => {
  it("components stop at maxComponents", () => {
    const { port } = world({ maxComponents: 2 });
    port.components.define("x-a", {});
    port.components.define("x-b", {});
    assert.throws(() => port.components.define("x-c", {}), over("maxComponents"));
    assert.throws(() => port.components.define("x-a", {}), (e) => e.code === "already-defined");
  });

  it("the default component limit is 1024", () => {
    const { port } = world();
    for (let i = 0; i < 1024; i++) port.components.define(`x-c${i}`, {});
    assert.throws(() => port.components.define("x-last", {}), over("maxComponents"));
  });

  it("an event type given to listen is held to maxNameBytes", () => {
    const { port, root } = world({ maxNameBytes: 8 });
    port.events.listen(root, "a".repeat(8), () => {});
    port.events.listen("host", "a".repeat(8), () => {});
    for (const target of [root, "host"]) {
      assert.throws(() => port.events.listen(target, "a".repeat(9), () => {}), over("maxNameBytes"));
    }
  });

  it("a component tag is held to maxNameBytes before it is scanned", () => {
    const { port } = world({ maxNameBytes: 8 });
    port.components.define("x-abcdef", {});
    assert.throws(() => port.components.define("x-abcdefg", {}), over("maxNameBytes"));
    // Too long and also malformed: the size is what is reported.
    assert.throws(() => port.components.define("!".repeat(100), {}), over("maxNameBytes"));
    assert.throws(() => port.events.listen("host", "!".repeat(100), () => {}), over("maxNameBytes"));
  });
});
