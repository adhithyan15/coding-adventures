// CWE-460: a tree change that runs out of stack part way must leave the tree
// as it was, not half changed. The only failure a caller can provoke inside a
// change is a RangeError from a deep stack, so each operation is tried at every
// remaining depth, from "no room to start" up to "room to finish". Whatever
// happens, the tree is wholly before or wholly after.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createDomBudget, createRecordingDom } from "../dist/index.js";

const budget = createDomBudget();

/** P holds four <p><i/></p>, Q holds four <b>. */
function world() {
  const { port, control } = createRecordingDom({ budget });
  const t = port.tree;
  const make = (name, parent) => {
    const node = t.create(name);
    t.append(parent, node);
    return node;
  };
  const P = make("div", t.documentRoot());
  const Q = t.create("div");
  const olds = [];
  for (let i = 0; i < 4; i++) {
    const p = make("p", P);
    olds.push(p, make("i", p));
  }
  const news = [0, 1, 2, 3].map(() => make("b", Q));
  port.focus.focus(olds[0]);
  return { port, control, t, P, Q, olds, news };
}

/** Everything observable about the two lists, as one string. */
function state({ port, control, t, P, Q, olds, news }) {
  const nodes = [P, Q, ...olds, ...news];
  const name = (node) => nodes.indexOf(node);
  const rows = nodes.map((node) => {
    try {
      return `${name(t.parent(node) ?? -1)}:${t.children(node).map(name)}`;
    } catch (error) {
      return error.problem;
    }
  });
  const active = port.focus.active();
  return `${rows.join("|")} live=${control.liveNodes()} focus=${active === null ? "-" : name(active)}`;
}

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
    // The stack was too deep even to get back to `act`.
  }
  return thrown;
}

const OPERATIONS = {
  "replaceChildren with another node's children": (w) => w.t.replaceChildren(w.P, w.news),
  "replaceChildren keeping a grandchild": (w) => w.t.replaceChildren(w.P, [w.olds[1], w.news[0]]),
  "setText": (w) => w.t.setText(w.P, "x"),
  "remove": (w) => w.t.remove(w.olds[2]),
  "append moving to another parent": (w) => w.t.append(w.Q, w.olds[2]),
  "append moving within a parent": (w) => w.t.append(w.P, w.olds[0]),
};

describe("CWE-460: a tree change is all or nothing when the stack runs out", () => {
  for (const [label, act] of Object.entries(OPERATIONS)) {
    it(label, () => {
      const untouched = world();
      const before = state(untouched);
      const changed = world();
      act(changed);
      const after = state(changed);
      assert.notEqual(before, after);

      const seen = new Set();
      for (let spare = 0; spare < 600; spare++) {
        const w = world();
        const thrown = nearTheLimit(spare, () => act(w));
        const now = state(w);
        assert.ok(now === before || now === after, `spare=${spare} ${thrown?.name}: ${now}`);
        if (now === before) assert.ok(thrown instanceof RangeError, `spare=${spare}: ${thrown}`);
        seen.add(now);
        if (now === after && thrown === null) break;
      }
      // Negative control: the sweep really did see both sides.
      assert.deepEqual([...seen].sort(), [before, after].sort());
    });
  }
});

describe("negative control: what a retired node held is dropped", () => {
  it("a listener that removes an ancestor mid-dispatch silences it", () => {
    const { port } = createRecordingDom({ budget });
    const outer = port.tree.create("div");
    const inner = port.tree.create("p");
    port.tree.append(port.tree.documentRoot(), outer);
    port.tree.append(outer, inner);
    const heard = [];
    port.events.listen(inner, "go", () => {
      heard.push("inner");
      port.tree.remove(outer);
    });
    port.events.listen(outer, "go", () => heard.push("outer"));
    port.events.dispatch(inner, { type: "go", bubbles: true });
    assert.deepEqual(heard, ["inner"]);
  });
});
