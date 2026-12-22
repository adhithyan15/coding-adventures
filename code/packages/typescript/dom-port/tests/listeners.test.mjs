// CWE-407 / CWE-770: disposing a listener must free what listening took.
// An empty list kept per event type is memory nobody is charged for, and a
// `listen` that walks every list gets slower each time.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomBudgetError, createDomBudget, createRecordingDom } from "../dist/index.js";

function world(overrides) {
  const { port, control } = createRecordingDom({ budget: createDomBudget(overrides), maxLog: 0 });
  return { port, control, root: port.tree.documentRoot() };
}

describe("CWE-770: a disposed listener leaves nothing behind", () => {
  for (const target of ["root", "host"]) {
    it(`listen and dispose leave no event type on the ${target}`, () => {
      const w = world();
      const on = target === "host" ? "host" : w.root;
      const keep = w.port.events.listen(on, "kept", () => {});
      for (let i = 0; i < 1000; i++) w.port.events.listen(on, `t${i}`, () => {})();
      assert.equal(w.control.listenerTypes(on), 1, "only the live listener's type remains");
      keep();
      assert.equal(w.control.listenerTypes(on), 0);
    });
  }

  it("CWE-407: listen does not slow down with the number of types ever used", () => {
    const run = (pairs) => {
      const { port, root } = world();
      const started = performance.now();
      for (let i = 0; i < pairs; i++) port.events.listen(root, `t${i}`, () => {})();
      return performance.now() - started;
    };
    const small = run(20_000);
    const large = run(40_000);
    assert.ok(large <= Math.max(2.5 * small, 250), `${small.toFixed(0)}ms doubled to ${large.toFixed(0)}ms`);
  });

  it("negative control: the per-target limit counts live listeners across types", () => {
    const w = world({ maxListenersPerTarget: 3 });
    const listen = (type, listener = () => {}) => w.port.events.listen(w.root, type, listener);
    const heard = [];
    const same = () => heard.push("same");
    const first = listen("a", same);
    listen("a", same);
    const other = listen("b");
    assert.throws(() => listen("c"), DomBudgetError);
    first();
    first(); // a second call of a disposer does nothing
    listen("c");
    assert.throws(() => listen("d"), DomBudgetError);
    w.port.events.dispatch(w.root, { type: "a" });
    assert.deepEqual(heard, ["same"], "one of the two registrations is left");
    other();
    listen("d");
  });

  it("a disposer of a removed node is harmless", () => {
    const w = world();
    const node = w.port.tree.create("p");
    const dispose = w.port.events.listen(node, "a", () => {});
    w.port.tree.remove(node);
    dispose();
  });
});
