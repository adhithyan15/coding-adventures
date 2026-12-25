// CWE-1321: a hole in a caller's array is not an element. Reading one goes up
// the prototype chain, so a polluted root prototype chose what was "in" the
// array: an attribute to observe, or a node to move.
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { once } from "node:events";
import { Worker } from "node:worker_threads";

import { DomInputError, createDomBudget, createRecordingDom } from "../dist/index.js";

const refusedAs = (code) => (error) => error instanceof DomInputError && error.code === code;

describe("CWE-1321: holes in caller arrays are refused", () => {
  it("in a realm whose root prototype has an element", async () => {
    const worker = new Worker(new URL("./array-holes-worker.mjs", import.meta.url));
    const [results] = await once(worker, "message");
    await worker.terminate();
    assert.deepEqual(results, {
      define: "observed-attributes",
      seen: [],
      own: "accepted",
      children: "children",
      childrenMoved: false,
      ownChildren: "accepted",
      polluted: true,
    });
    assert.equal(Object.hasOwn(Object.getPrototypeOf({}), "0"), false);
  });

  it("wherever the hole is, and with nothing polluted", () => {
    const { port } = createRecordingDom({ budget: createDomBudget() });
    const host = port.tree.create("div");
    const child = port.tree.create("p");
    // eslint-disable-next-line no-sparse-arrays
    assert.throws(() => port.tree.replaceChildren(host, [child, , child]), refusedAs("children"));
    assert.throws(
      () => port.components.define("x-a", { observedAttributes: new Array(2) }),
      refusedAs("observed-attributes"),
    );
    assert.equal(port.tree.parent(child), null);
  });
});
