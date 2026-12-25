// The tree sub-port: structure, handles, hierarchy and budgets.
import { sameNodes } from "./same-nodes.mjs";
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DomBudgetError,
  DomHandleError,
  DomInputError,
  REFUSED_ELEMENTS,
  createDomBudget,
  createRecordingDom,
} from "../dist/index.js";

const fresh = (overrides = {}) => createRecordingDom({ budget: createDomBudget(overrides) });
const isBudget = (limit) => (error) => error instanceof DomBudgetError && error.limit === limit;
const isHandle = (problem) => (error) => error instanceof DomHandleError && error.problem === problem;
const isInput = (code) => (error) => error instanceof DomInputError && error.code === code;

/** A chain of `n` divs, returned outermost first, built detached. */
function chain(port, n) {
  const nodes = [];
  for (let i = 0; i < n; i++) {
    const div = port.tree.create("div");
    if (nodes.length > 0) port.tree.append(nodes.at(-1), div);
    nodes.push(div);
  }
  return nodes;
}

describe("structure", () => {
  it("builds, reads and outlines a tree", () => {
    const { port, control } = fresh();
    const { tree } = port;
    const root = tree.documentRoot();
    const list = tree.create("ul");
    const first = tree.create("li");
    const second = tree.create("li");
    tree.setText(first, "one");
    tree.setText(second, "two");
    tree.append(list, first);
    tree.append(list, second);
    tree.append(root, list);

    assert.equal(tree.localName(list), "ul");
    assert.equal(tree.parent(list), root);
    assert.equal(tree.parent(root), null, "the document node is never exposed");
    sameNodes(tree.children(list), [first, second]);
    assert.equal(tree.text(list), "onetwo");
    assert.equal(tree.localName(tree.children(first)[0]), null, "a text node has no name");
    assert.ok(tree.contains(root, second));
    assert.ok(tree.contains(second, second));
    assert.ok(!tree.contains(second, list));
    assert.equal(control.outline(), '<body>\n  <ul>\n    <li>\n      "one"\n    <li>\n      "two"');
    assert.ok(Object.isFrozen(tree.children(list)));
  });

  it("moves a node that already has a parent", () => {
    const { port } = fresh();
    const { tree } = port;
    const [a, b, c] = [tree.create("div"), tree.create("div"), tree.create("span")];
    tree.append(a, c);
    tree.append(b, c);
    assert.deepEqual(tree.children(a), []);
    sameNodes(tree.children(b), [c]);
  });

  it("setText replaces children, and empty text leaves none", () => {
    const { port, control } = fresh();
    const { tree } = port;
    const div = tree.create("div");
    tree.append(div, tree.create("span"));
    const before = control.liveNodes();
    tree.setText(div, "<b>not markup</b>");
    assert.equal(tree.text(div), "<b>not markup</b>", "text is never parsed (CWE-79)");
    assert.equal(tree.children(div).length, 1);
    assert.equal(control.liveNodes(), before, "span retired, text node made");
    tree.setText(div, "");
    assert.equal(tree.children(div).length, 0);
  });

  it("replaceChildren keeps incoming children and retires the rest", () => {
    const { port, control } = fresh();
    const { tree } = port;
    const parent = tree.create("div");
    const keep = tree.create("p");
    const drop = tree.create("p");
    tree.append(parent, keep);
    tree.append(parent, drop);
    const added = tree.create("span");
    const live = control.liveNodes();
    tree.replaceChildren(parent, [added, keep]);
    sameNodes(tree.children(parent), [added, keep]);
    assert.equal(control.liveNodes(), live - 1);
    assert.throws(() => tree.localName(drop), isHandle("retired"));
  });
});

describe("handles (CWE-20, CWE-639, CWE-416 in spirit)", () => {
  it("refuses forged values, primitives and another port's handles", () => {
    const one = fresh();
    const two = fresh();
    const foreign = two.port.tree.create("div");
    const forged = [{}, Object.freeze(Object.create(null)), null, undefined, 0, "div", Symbol("x"), () => {}, foreign];
    for (const value of forged) {
      assert.throws(() => one.port.tree.localName(value), isHandle("foreign"));
      assert.throws(() => one.port.tree.append(one.port.tree.documentRoot(), value), isHandle("foreign"));
    }
  });

  it("handles carry nothing: frozen, empty, null prototype", () => {
    const { port } = fresh();
    const handle = port.tree.create("div");
    assert.ok(Object.isFrozen(handle));
    assert.equal(Object.getPrototypeOf(handle), null);
    assert.deepEqual(Reflect.ownKeys(handle), []);
  });

  it("retires a removed subtree and refuses its handles afterwards", () => {
    const { port, control } = fresh();
    const { tree } = port;
    const [outer, inner] = chain(port, 2);
    tree.append(tree.documentRoot(), outer);
    const live = control.liveNodes();
    tree.remove(outer);
    assert.equal(control.liveNodes(), live - 2);
    for (const op of [() => tree.text(inner), () => tree.append(tree.documentRoot(), outer), () => tree.remove(inner)]) {
      assert.throws(op, isHandle("retired"));
    }
  });

  it("refuses the wrong kind of node", () => {
    const { port } = fresh();
    const div = port.tree.create("div");
    port.tree.setText(div, "x");
    const text = port.tree.children(div)[0];
    assert.throws(() => port.tree.append(text, port.tree.create("b")), isHandle("kind"));
    assert.throws(() => port.attributes.set(text, "a", "b"), isHandle("kind"));
  });
});

describe("hierarchy (CWE-674, CWE-835)", () => {
  it("refuses cycles", () => {
    const { port } = fresh();
    const [a, , c] = chain(port, 3);
    assert.throws(() => port.tree.append(c, a), isInput("hierarchy"));
    assert.throws(() => port.tree.append(a, a), isInput("hierarchy"));
    assert.throws(() => port.tree.replaceChildren(c, [a]), isInput("hierarchy"));
  });

  it("refuses removing the root, and duplicate children in replaceChildren", () => {
    const { port } = fresh();
    const { tree } = port;
    assert.throws(() => tree.remove(tree.documentRoot()), isInput("hierarchy"));
    const x = tree.create("i");
    assert.throws(() => tree.replaceChildren(tree.documentRoot(), [x, x]), isInput("hierarchy"));
    assert.throws(() => tree.replaceChildren(tree.documentRoot(), "nope"), isInput("children"));
    const shadow = port.components.attachShadow(tree.create("x-host"));
    assert.throws(() => tree.append(tree.documentRoot(), shadow), isInput("hierarchy"));
    assert.throws(() => tree.replaceChildren(tree.documentRoot(), [shadow]), isInput("hierarchy"));
    assert.throws(() => tree.remove(shadow), isInput("hierarchy"));
  });
});

describe("element names (CWE-20, CWE-79)", () => {
  it("accepts plain and custom names", () => {
    const { port } = fresh();
    for (const name of ["div", "h1", "mos-venture-chrome", "x-a1-b2"]) {
      assert.equal(port.tree.localName(port.tree.create(name)), name);
    }
  });

  it("refuses malformed names", () => {
    const { port } = fresh();
    for (const name of ["", "Div", "1a", "a b", "a-", "-a", "a--b", "svg:rect", "a\u0000", "é", "<div>", 7, null]) {
      assert.throws(
        () => port.tree.create(name),
        (error) => error instanceof DomInputError,
        JSON.stringify(String(name)),
      );
    }
  });

  it("refuses every element that runs or loads code", () => {
    const { port } = fresh();
    assert.ok(REFUSED_ELEMENTS.includes("script"));
    assert.ok(Object.isFrozen(REFUSED_ELEMENTS));
    for (const name of REFUSED_ELEMENTS) {
      assert.throws(() => port.tree.create(name), isInput("refused-element"), name);
    }
  });
});

describe("budgets (CWE-400, CWE-674, CWE-770)", () => {
  it("maxNodes counts live nodes, and retiring releases them", () => {
    // The document and the root element are 2 nodes already.
    const { port, control } = fresh({ maxNodes: 5 });
    const { tree } = port;
    const made = [tree.create("a"), tree.create("b"), tree.create("i")];
    assert.equal(control.liveNodes(), 5);
    assert.throws(() => tree.create("u"), isBudget("maxNodes"));
    assert.throws(() => tree.setText(made[0], "x"), isBudget("maxNodes"));
    tree.append(tree.documentRoot(), made[0]);
    tree.remove(made[0]);
    assert.equal(tree.localName(tree.create("u")), "u", "a slot was released");
  });

  it("maxDepth: a node may sit at depth maxDepth and no deeper", () => {
    const maxDepth = 6;
    const { port } = fresh({ maxDepth });
    const { tree } = port;
    // The root element is depth 1, so a chain of maxDepth - 1 fits under it.
    const fits = chain(port, maxDepth - 1);
    tree.append(tree.documentRoot(), fits[0]);
    assert.throws(() => tree.append(fits.at(-1), tree.create("b")), isBudget("maxDepth"));
    assert.throws(() => tree.setText(fits.at(-1), "x"), isBudget("maxDepth"));
    // Off by one in the other direction: one level shallower still accepts a child.
    tree.append(fits.at(-2), tree.create("b"));
    // A detached chain that is too tall is refused as a whole, and nothing moves.
    const tall = chain(port, maxDepth);
    assert.throws(() => tree.append(tree.documentRoot(), tall[0]), isBudget("maxDepth"));
    assert.equal(tree.parent(tall[0]), null);
    assert.throws(() => tree.replaceChildren(tree.documentRoot(), [tall[0]]), isBudget("maxDepth"));
    assert.equal(tree.children(tree.documentRoot()).length, 1, "the failed replace changed nothing");
  });

  it("a detached chain is bounded by maxDepth too", () => {
    // The top of a detached subtree counts as depth 1, like the root element.
    const { port } = fresh({ maxDepth: 4 });
    const pieces = chain(port, 4);
    assert.throws(() => port.tree.append(pieces.at(-1), port.tree.create("b")), isBudget("maxDepth"));
  });

  it("maxTextBytes and maxNameBytes", () => {
    const { port } = fresh({ maxTextBytes: 4, maxNameBytes: 8 });
    const div = port.tree.create("div");
    port.tree.setText(div, "abcd");
    assert.throws(() => port.tree.setText(div, "abcde"), isBudget("maxTextBytes"));
    assert.throws(() => port.tree.setText(div, "\u{1F600}a"), isBudget("maxTextBytes"));
    assert.equal(port.tree.text(div), "abcd", "a refused write changed nothing");
    assert.throws(() => port.tree.create("abcdefghi"), isBudget("maxNameBytes"));
    assert.throws(() => port.tree.setText(div, 5), isInput("not-a-string"));
  });

  it("deep trees are walked without recursion", () => {
    const depth = 5_000;
    const { port } = fresh({ maxDepth: depth + 10, maxNodes: depth + 100 });
    const nodes = chain(port, depth);
    port.tree.setText(nodes.at(-1), "bottom");
    port.tree.append(port.tree.documentRoot(), nodes[0]);
    assert.equal(port.tree.text(nodes[0]), "bottom");
    assert.equal(port.tree.queryAll(port.tree.documentRoot(), "div").length, depth);
    port.tree.remove(nodes[0]);
  });
});

describe("call log", () => {
  it("records operation names only, and caps its length", () => {
    const { port, control } = createRecordingDom({ budget: createDomBudget(), maxLog: 3 });
    port.tree.documentRoot();
    port.tree.create("div");
    port.tree.create("div");
    port.tree.create("div");
    assert.deepEqual(control.calls.map((c) => c.operation), ["tree.documentRoot", "tree.create", "tree.create"]);
    assert.equal(control.droppedCalls, 1);
    assert.ok(Object.isFrozen(control.calls));
  });
});

describe("negative control: the node comparison tells handles apart", () => {
  it("sameNodes refuses another node, another order and another length", () => {
    const { port } = createRecordingDom({ budget: createDomBudget() });
    const [a, b] = [port.tree.create("p"), port.tree.create("p")];
    sameNodes([a, b], [a, b]);
    for (const wrong of [[b, a], [a, a], [a], [a, b, b]]) assert.throws(() => sameNodes(wrong, [a, b]));
  });
});
