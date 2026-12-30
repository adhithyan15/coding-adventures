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
    assert.ok(w.work() >= 1);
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

/*
 * One node at a time must not cost the length of its parent's list: 99,000
 * removals took 35 s. The shapes are the reviewer's: remove each child,
 * append each again to the same parent, move each to another parent.
 */
describe("CWE-407: taking one child at a time is linear", () => {
  const SHAPES = {
    "remove each": (tree, kids) => kids.forEach((kid) => tree.remove(kid)),
    "append each again to its own parent": (tree, kids, parent) => kids.forEach((kid) => tree.append(parent, kid)),
    "move each to another parent": (tree, kids, parent, other) => kids.forEach((kid) => tree.append(other, kid)),
    "replaceChildren one node at a time": (tree, kids, parent, other) =>
      kids.forEach((kid) => tree.replaceChildren(tree.create("div"), [kid])),
  };
  for (const [label, shape] of Object.entries(SHAPES)) {
    it(label, () => {
      for (const n of [1_000, 4_000]) {
        const { port, control } = createRecordingDom({ budget: createDomBudget() });
        const parent = port.tree.create("div");
        const other = port.tree.create("div");
        const kids = [];
        for (let i = 0; i < n; i++) {
          const kid = port.tree.create("p");
          port.tree.append(parent, kid);
          kids.push(kid);
        }
        const before = control.childListWork();
        shape(port.tree, kids, parent, other);
        const work = control.childListWork() - before;
        assert.ok(work >= n && work <= 2 * n, `${work} for ${n}`);
      }
    });
  }
});

/*
 * The child list is a doubly linked list, so it is checked against a plain
 * array model over many changes: both directions, parents, and what was
 * retired must agree after every one.
 */
describe("negative control: the child lists agree with an array model", () => {
  it("over 4,000 changes from a fixed seed", () => {
    const { port, control } = createRecordingDom({ budget: createDomBudget() });
    const { tree } = port;
    let seed = 1;
    const pick = (n) => (seed = (seed * 48271) % 2147483647) % n;
    const parents = [0, 1, 2].map(() => tree.create("div"));
    const model = parents.map(() => []);
    const make = () => tree.create("p");
    const take = (kid) => {
      for (const list of model) {
        const at = list.indexOf(kid);
        if (at >= 0) list.splice(at, 1);
      }
    };
    for (let step = 0; step < 4_000; step++) {
      const p = pick(3);
      const all = model.flat();
      const some = () => (all.length > 0 && pick(4) > 0 ? all[pick(all.length)] : make());
      const change = pick(8);
      if (change < 4) {
        const kid = some();
        tree.append(parents[p], kid);
        take(kid);
        model[p].push(kid);
      } else if (change < 6 && all.length > 0) {
        const kid = all[pick(all.length)];
        tree.remove(kid);
        take(kid);
      } else if (change === 6) {
        const incoming = [...new Set([some(), some(), some()])].slice(0, pick(4));
        tree.replaceChildren(parents[p], incoming);
        incoming.forEach(take);
        model[p] = incoming;
      } else {
        tree.setText(parents[p], "");
        model[p] = [];
      }
      for (let i = 0; i < 3; i++) {
        sameNodes(tree.children(parents[i]), model[i], `children of ${i} at step ${step}`);
        for (const kid of model[i]) assert.ok(tree.parent(kid) === parents[i], `parent at step ${step}`);
      }
    }
    // Every node that left a list other than by moving was retired and uncounted.
    const listed = model.flat().length;
    assert.ok(control.liveNodes() >= 2 + 3 + listed);
  });
});

// CWE-407: whether each incoming child is an ancestor of the target, and how
// deep it would sit, needs the target's ancestors once, not once a child.
describe("CWE-407: replaceChildren walks the target's ancestors once", () => {
  const DEPTH = 200;
  const deep = () => {
    const { port, control } = createRecordingDom({ budget: createDomBudget({ maxDepth: DEPTH + 1 }) });
    const chain = [port.tree.documentRoot()];
    for (let i = 1; i < DEPTH; i++) {
      const node = port.tree.create("div");
      port.tree.append(chain.at(-1), node);
      chain.push(node);
    }
    return { port, control, chain, target: chain.at(-1) };
  };

  it("1,000 children at depth 200 cost the depth, not the product", () => {
    const { port, control, target } = deep();
    const kids = Array.from({ length: 1_000 }, () => port.tree.create("p"));
    const before = control.ancestorSteps();
    port.tree.replaceChildren(target, kids);
    const steps = control.ancestorSteps() - before;
    assert.ok(steps >= DEPTH && steps <= 3 * DEPTH, String(steps));
    sameNodes(port.tree.children(target), kids);
  });

  it("negative control: an ancestor, the target itself and a too tall child are still refused", () => {
    const { port, chain, target } = deep();
    const fine = port.tree.create("p");
    for (const ancestor of [chain[1], chain[DEPTH - 2], target]) {
      assert.throws(() => port.tree.replaceChildren(target, [fine, ancestor]), { code: "hierarchy" });
    }
    const tall = port.tree.create("div");
    port.tree.append(tall, port.tree.create("div"));
    assert.throws(() => port.tree.replaceChildren(target, [fine, tall]), { limit: "maxDepth" });
    port.tree.replaceChildren(target, [fine]);
    sameNodes(port.tree.children(target), [fine]);
  });
});
