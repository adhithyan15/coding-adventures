// The reviewer's round 4 probes that no other file covers, kept as tests:
// r1 (worst-case class scan), r7 (invariants at every stack depth, through
// callbacks too), r8 (counters after a stack overflow) and r10 (URL strings).
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomBudgetError, createDomBudget, createRecordingDom, isScriptUrl } from "../dist/index.js";

const fresh = (overrides = {}) => createRecordingDom({ budget: createDomBudget(overrides) });

/** Run `act` with `spare` frames between it and the deepest this stack goes. */
function nearTheLimit(spare, act) {
  let left = -1;
  let thrown = null;
  function dive() {
    try {
      dive();
    } catch (error) {
      if (left === -1) left = spare;
      if (left > 0) {
        left -= 1;
        throw error;
      }
      if (left === 0) {
        left = -2;
        try {
          act();
        } catch (inner) {
          thrown = inner;
        }
        return;
      }
      throw error;
    }
  }
  try {
    dive();
  } catch {
    // Too deep even to get back to `act`.
  }
  return thrown;
}

describe("r1, CWE-400: the longest class on many elements stays within the steps", () => {
  it("several complexes over a shared three-byte class are refused", () => {
    const { port } = fresh({ maxSelectorSteps: 100_000 });
    const value = "\u4e2d".repeat(64 * 1024);
    const host = port.tree.create("div");
    port.tree.append(port.tree.documentRoot(), host);
    for (let i = 0; i < 200; i++) {
      const p = port.tree.create("p");
      port.attributes.set(p, "class", value);
      port.tree.append(host, p);
    }
    for (const selector of [".b", ".b.b.b.b", "p.b, p.c, p.d, p.e"]) {
      assert.throws(() => port.tree.queryAll(host, selector), DomBudgetError, selector);
    }
  });
});

describe("r7, CWE-460: the tree stays whole at every stack depth", () => {
  function world() {
    const { port, control } = fresh();
    const t = port.tree;
    const root = t.documentRoot();
    const P = t.create("div");
    const Q = t.create("div");
    t.append(root, P);
    t.append(root, Q);
    const kids = [];
    for (let i = 0; i < 4; i++) {
      const kid = t.create("p");
      t.setText(kid, `x${i}`);
      t.append(P, kid);
      kids.push(kid);
      t.append(Q, t.create("p"));
    }
    port.components.define("x-c", { connected() {}, attributeChanged() {}, observedAttributes: ["a"] });
    const X = t.create("x-c");
    t.append(root, X);
    return { port, control, t, root, P, Q, kids, X };
  }

  /** Every child points back at its parent, none is listed twice, all are counted. */
  function assertWhole({ control, t, root }) {
    const seen = new Set();
    const stack = [root];
    let count = 2; // the document and the root element
    while (stack.length > 0) {
      const node = stack.pop();
      for (const child of t.children(node)) {
        assert.ok(!seen.has(child), "a node in two lists");
        seen.add(child);
        assert.ok(t.parent(child) === node, "parent mismatch");
        count += 1;
        stack.push(child);
      }
    }
    // Detached new elements are live but unreachable.
    assert.ok(control.liveNodes() >= count && control.liveNodes() <= count + 1, `${control.liveNodes()} vs ${count}`);
  }

  const OPERATIONS = {
    "move by append": (w) => w.t.append(w.Q, w.kids[0]),
    "append within a parent": (w) => w.t.append(w.P, w.kids[0]),
    remove: (w) => w.t.remove(w.kids[1]),
    replaceChildren: (w) => w.t.replaceChildren(w.Q, [w.kids[0], w.kids[2]]),
    setText: (w) => w.t.setText(w.P, "hello"),
    "set an observed attribute": (w) => w.port.attributes.set(w.X, "a", "1"),
    "create and append a component": (w) => w.t.append(w.P, w.t.create("x-c")),
  };

  for (const [label, act] of Object.entries(OPERATIONS)) {
    it(label, () => {
      let finished = false;
      for (let spare = 0; spare < 600 && !finished; spare++) {
        const w = world();
        finished = nearTheLimit(spare, () => act(w)) === null;
        assertWhole(w);
      }
      assert.ok(finished, "the sweep reached a depth where the operation fits");
    });
  }
});

describe("r8, CWE-664: a stack overflow leaves no counter behind", () => {
  it("dispatch works as before after many overflows inside operations", () => {
    const { port, control } = fresh({ maxCallbacksPerOperation: 5, maxDispatchDepth: 2 });
    let heard = 0;
    port.events.listen("host", "go", () => heard++);
    port.components.define("x-c", { attributeChanged() {}, observedAttributes: ["a"] });
    const X = port.tree.create("x-c");
    port.tree.append(port.tree.documentRoot(), X);
    let overflows = 0;
    for (let spare = 0; spare < 300; spare++) {
      for (const act of [() => port.attributes.set(X, "a", "1"), () => port.events.dispatch("host", { type: "go" })]) {
        if (nearTheLimit(spare, act) !== null) overflows += 1;
      }
    }
    assert.ok(overflows > 0, "the sweep did overflow inside operations");
    // Ordinary refusals too: each leaves an operation by throwing.
    const root = port.tree.documentRoot();
    for (let i = 0; i < 10; i++) assert.throws(() => port.tree.append(root, root));
    // More calls than the cap inside one operation: none of it carries over.
    const before = heard;
    for (let i = 0; i < 50; i++) port.events.dispatch("host", { type: "go" });
    assert.equal(heard, before + 50);
    assert.ok(control.errors.every((error) => error instanceof RangeError));
  });
});

/*
 * r10. `isScriptUrl` removes ASCII controls and space, as a browser's URL
 * parser does, and compares the scheme. These strings are not script URLs to
 * that parser, so they are accepted as written. README "Known limits" says so.
 */
describe("r10, CWE-79: which spellings are refused, and which are left to an adapter", () => {
  it("refuses the spellings a URL parser would run", () => {
    for (const value of ["\u0000javascript:x", " \u000bjavascript:x", "JaVaScRiPt:x", "java\tscr\nipt:x"]) {
      assert.ok(isScriptUrl(value), JSON.stringify(value));
    }
  });

  it("accepts literal strings that only an HTML decoder or a confused adapter would turn into one", () => {
    for (const value of [
      "java\u00adscript:alert(1)",
      "java\u200bscript:x",
      "\ufeffjavascript:x",
      "javascript\uff1ax",
      "javascript&#58;alert(1)",
      "&#106;avascript:x",
    ]) {
      assert.ok(!isScriptUrl(value), JSON.stringify(value));
    }
    const { port } = fresh();
    const a = port.tree.create("a");
    port.attributes.set(a, "srcset", "javascript:alert(1) 1x");
    port.attributes.set(a, "srcdoc", "<script>alert(1)</script>");
    assert.equal(port.attributes.get(a, "srcset"), "javascript:alert(1) 1x");
  });
});
