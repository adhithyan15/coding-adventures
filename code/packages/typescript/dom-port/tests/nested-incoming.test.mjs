// CWE-400/407/770: `replaceChildren` may be given nodes that sit inside each
// other. Every one of them becomes a direct child of the target, so what moves
// *with* a node is its subtree less the other incoming nodes:
//
//   given [a, b, c]     a > b > c > leaves        target
//                                        becomes  ├─ a
//                                                 ├─ b
//                                                 └─ c > leaves
//
// Walking each incoming node's whole subtree visits a node once per incoming
// ancestor: O(n x depth) work and memory, and `connected` once per ancestor.
// Counted, not timed: `control.subtreeVisits()`.
import { sameNodes } from "./same-nodes.mjs";
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomBudgetError, createDomBudget, createRecordingDom } from "../dist/index.js";

const CHAIN = 40;
const LEAVES = 200;
const NODES = CHAIN + LEAVES;

/** A detached chain of CHAIN elements, the deepest holding LEAVES more. */
function nested(limits = {}) {
  const { port, control } = createRecordingDom({ budget: createDomBudget(limits) });
  const { tree } = port;
  const seen = [];
  port.components.define("x-a", { connected: (node) => seen.push(node) });
  const chain = [tree.create("x-a")];
  while (chain.length < CHAIN) {
    const next = tree.create("x-a");
    tree.append(chain.at(-1), next);
    chain.push(next);
  }
  const leaves = [];
  for (let i = 0; i < LEAVES; i++) {
    const leaf = tree.create("x-a");
    tree.append(chain.at(-1), leaf);
    leaves.push(leaf);
  }
  const before = control.subtreeVisits();
  return { port, control, tree, seen, chain, leaves, work: () => control.subtreeVisits() - before };
}

const overCalls = (error) => error instanceof DomBudgetError && error.limit === "maxCallbacksPerOperation";

describe("CWE-407: nested incoming nodes are walked once", () => {
  it("into a detached target", () => {
    const w = nested();
    const target = w.tree.create("section");
    w.tree.replaceChildren(target, w.chain);
    assert.ok(w.work() <= NODES, `${w.work()} visits for ${NODES} nodes`);
    sameNodes(w.tree.children(target), w.chain);
    sameNodes(w.tree.children(w.chain.at(-1)), w.leaves);
    for (const node of w.chain.slice(0, -1)) assert.equal(w.tree.children(node).length, 0);
  });

  it("into the document: each element is connected once, in document order", () => {
    const w = nested();
    w.tree.replaceChildren(w.tree.documentRoot(), w.chain);
    assert.ok(w.work() <= 2 * NODES + 1, `${w.work()} visits for ${NODES} nodes`);
    sameNodes(w.seen, [...w.chain, ...w.leaves]);
    assert.deepEqual(w.control.errors, []);
  });

  it("deepest first: the order given is the order connected", () => {
    const w = nested();
    w.tree.replaceChildren(w.tree.documentRoot(), [...w.chain].reverse());
    sameNodes(w.seen, [w.chain.at(-1), ...w.leaves, ...w.chain.slice(0, -1).reverse()]);
  });

  it("a node in an incoming node's shadow tree is not walked twice", () => {
    const { port, control } = createRecordingDom({ budget: createDomBudget() });
    const host = port.tree.create("div");
    const inner = port.tree.create("div");
    port.tree.append(port.components.attachShadow(host), inner);
    for (let i = 0; i < 20; i++) port.tree.append(inner, port.tree.create("i"));
    const target = port.tree.create("section");
    const before = control.subtreeVisits();
    port.tree.replaceChildren(target, [host, inner]);
    // host, its shadow root, inner and twenty leaves.
    assert.equal(control.subtreeVisits() - before, 23);
  });
});

describe("CWE-770: too many planned calls are refused before the plan is finished", () => {
  it("a nested shape over the budget changes nothing", () => {
    const w = nested({ maxCallbacksPerOperation: 50 });
    assert.throws(() => w.tree.replaceChildren(w.tree.documentRoot(), w.chain), overCalls);
    assert.ok(w.work() <= 2 * NODES, `${w.work()} visits for ${NODES} nodes`);
    assert.deepEqual(w.seen, []);
    assert.equal(w.tree.parent(w.chain[0]), null);
    assert.equal(w.tree.parent(w.chain[1]), w.chain[0]);
  });

  it("later incoming nodes are not walked once the budget is passed", () => {
    const { port, control } = createRecordingDom({ budget: createDomBudget({ maxCallbacksPerOperation: 60 }) });
    const { tree } = port;
    port.components.define("x-a", { connected() {} });
    const hosts = [];
    for (let i = 0; i < 10; i++) {
      const host = tree.create("x-a");
      for (let j = 0; j < 49; j++) tree.append(host, tree.create("x-a"));
      hosts.push(host);
    }
    const before = control.subtreeVisits();
    assert.throws(() => tree.replaceChildren(tree.documentRoot(), hosts), overCalls);
    // 500 for the heights, then two hosts of 50 before the 61st call is planned.
    assert.ok(control.subtreeVisits() - before <= 600, `${control.subtreeVisits() - before} visits`);
  });
});

describe("the depth limit is applied to the tree the move makes", () => {
  it("flattening a chain that is too deep to move whole is allowed", () => {
    const { port } = createRecordingDom({ budget: createDomBudget({ maxDepth: 4 }) });
    const { tree } = port;
    const a = tree.create("div");
    const b = tree.create("div");
    const c = tree.create("div");
    tree.append(a, b);
    tree.append(b, c);
    const holder = tree.create("div");
    const target = tree.create("div");
    tree.append(holder, target); // target at depth 2: a > b > c would reach 5
    tree.replaceChildren(target, [a, b, c]);
    sameNodes(tree.children(target), [a, b, c]);
  });

  it("negative control: depth that does move along is still refused", () => {
    const { port } = createRecordingDom({ budget: createDomBudget({ maxDepth: 4 }) });
    const { tree } = port;
    const [a, b, c, d] = [0, 1, 2, 3].map(() => tree.create("div"));
    tree.append(a, b);
    tree.append(b, c);
    tree.append(c, d);
    const holder = tree.create("div");
    const target = tree.create("div");
    tree.append(holder, target);
    // d leaves, but a > b > c still moves as one: 2 + 3 > 4.
    assert.throws(() => tree.replaceChildren(target, [a, d]), (error) => error.limit === "maxDepth");
    assert.equal(tree.parent(d), c);
  });
});

it("negative control: siblings are walked, connected and counted as before", () => {
  const { port, control } = createRecordingDom({ budget: createDomBudget() });
  const { tree } = port;
  const seen = [];
  port.components.define("x-a", { connected: (node) => seen.push(node) });
  const all = [];
  const hosts = [0, 1, 2].map(() => {
    const host = tree.create("x-a");
    const kid = tree.create("x-a");
    tree.append(host, kid);
    all.push(host, kid);
    return host;
  });
  const before = control.subtreeVisits();
  tree.replaceChildren(tree.documentRoot(), hosts);
  sameNodes(seen, all);
  assert.equal(control.subtreeVisits() - before, 12);
});
