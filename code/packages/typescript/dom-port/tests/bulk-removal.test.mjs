// CWE-407: taking many children from one parent must be linear. Removing them
// one at a time searches the list and shifts it for each, which is quadratic:
// 99,990 children took 6 s. Counted, not timed: `control.childListWork()` is
// the number of child-list entries visited to take nodes out of lists.
import { sameNodes } from "./same-nodes.mjs";
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createDomBudget, createRecordingDom } from "../dist/index.js";

const N = 5_000;

/** `source` and `other`, detached, with N and 3 children. */
function world() {
  const { port, control } = createRecordingDom({ budget: createDomBudget() });
  const { tree } = port;
  const source = tree.create("div");
  const other = tree.create("div");
  const kids = [];
  for (let i = 0; i < N; i++) {
    const p = tree.create("p");
    tree.append(source, p);
    kids.push(p);
  }
  const extra = [0, 1, 2].map(() => {
    const b = tree.create("b");
    tree.append(other, b);
    return b;
  });
  const before = control.childListWork();
  return { port, control, tree, source, other, kids, extra, work: () => control.childListWork() - before };
}

const names = (tree, node) => tree.children(node).map((child) => tree.localName(child));

describe("CWE-407: bulk removal is linear", () => {
  for (const [label, order] of [
    ["in order", (kids) => kids],
    ["reversed", (kids) => [...kids].reverse()],
  ]) {
    it(`replaceChildren moving every child of another node, ${label}`, () => {
      const w = world();
      const target = w.tree.create("section");
      const incoming = order(w.kids);
      w.tree.replaceChildren(target, incoming);
      assert.ok(w.work() <= 2 * N, `${w.work()} entries visited for ${N} children`);
      sameNodes(w.tree.children(target), incoming);
      assert.deepEqual(w.tree.children(w.source), []);
      assert.equal(w.tree.parent(incoming[0]), target);
    });
  }

  it("replaceChildren reordering a node's own children", () => {
    const w = world();
    const incoming = [...w.kids].reverse();
    w.tree.replaceChildren(w.source, incoming);
    assert.ok(w.work() <= 2 * N, String(w.work()));
    sameNodes(w.tree.children(w.source), incoming);
  });

  it("replaceChildren and setText retiring every child", () => {
    for (const retire of [
      (w) => w.tree.replaceChildren(w.source, []),
      (w) => w.tree.setText(w.source, "x"),
    ]) {
      const w = world();
      const live = w.control.liveNodes();
      retire(w);
      assert.ok(w.work() <= 2 * N, String(w.work()));
      assert.ok(w.control.liveNodes() <= live - N + 1);
      assert.throws(() => w.tree.parent(w.kids[0]), { problem: "retired" });
    }
  });

  it("negative control: what is not taken stays, in order, across several parents", () => {
    const w = world();
    const target = w.tree.create("section");
    const kept = w.kids[1];
    const moving = [w.extra[1], w.kids[2], w.kids[0]];
    w.tree.replaceChildren(target, moving);
    sameNodes(w.tree.children(target), moving);
    sameNodes(w.tree.children(w.other), [w.extra[0], w.extra[2]]);
    assert.equal(w.tree.children(w.source)[0], kept);
    assert.equal(w.tree.children(w.source).length, N - 2);
    assert.deepEqual(names(w.tree, w.other), ["b", "b"]);
  });

  it("negative control: the counter does count a single removal", () => {
    const w = world();
    w.tree.remove(w.kids[N - 1]);
    assert.ok(w.work() >= N);
  });
});

describe("negative control: taking one child takes that child", () => {
  it("remove and append leave the siblings in order, wherever the child was", () => {
    for (const at of [0, 1, 2]) {
      for (const take of [(tree, node) => tree.remove(node), (tree, node, to) => tree.append(to, node)]) {
        const { port } = createRecordingDom({ budget: createDomBudget() });
        const parent = port.tree.create("div");
        const elsewhere = port.tree.create("div");
        const kids = [0, 1, 2].map(() => {
          const node = port.tree.create("p");
          port.tree.append(parent, node);
          return node;
        });
        take(port.tree, kids[at], elsewhere);
        sameNodes(port.tree.children(parent), kids.filter((_, i) => i !== at));
      }
    }
  });
});
