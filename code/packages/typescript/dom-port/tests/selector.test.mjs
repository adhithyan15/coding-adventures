// The bounded selector subset: grammar, matching, refusals and cost.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomBudgetError, DomInputError, createDomBudget, createRecordingDom } from "../dist/index.js";
// Internal, not exported by the package: tested here as a unit.
import { parseSelector } from "../dist/selector.js";

const budget = createDomBudget();

/** <body><main id=m class="a b"><section data-k="v"><button type=range data-on-commit>…</button>… */
function page() {
  const { port, control } = createRecordingDom({ budget });
  const { tree, attributes } = port;
  const main = tree.create("main");
  attributes.set(main, "id", "m");
  attributes.set(main, "class", " a\tb ");
  const section = tree.create("section");
  attributes.set(section, "data-k", "v");
  const input = tree.create("input");
  attributes.set(input, "type", "range");
  attributes.set(input, "data-on-commit", "go");
  const button = tree.create("button");
  attributes.set(button, "data-on-click", "press");
  const other = tree.create("button");
  attributes.set(other, "data-venture-host-surface", "html");
  tree.append(section, input);
  tree.append(section, button);
  tree.append(main, section);
  tree.append(main, other);
  tree.append(tree.documentRoot(), main);
  return { port, control, main, section, input, button, other };
}

describe("matching the shapes the runtimes use", () => {
  it("attribute presence, exact values, lists and type selectors", () => {
    const { port, input, button, other } = page();
    const root = port.tree.documentRoot();
    const q = (s) => port.tree.queryAll(root, s);
    assert.deepEqual(q("[data-on-click], [data-on-activate]"), [button]);
    assert.deepEqual(q("input[type=range][data-on-commit]"), [input]);
    assert.deepEqual(q("button"), [button, other]);
    assert.deepEqual(q('[data-venture-host-surface="html"]'), [other]);
    assert.deepEqual(q("[data-venture-host-surface='html']"), [other]);
    assert.deepEqual(q('[data-venture-host-surface="webcomponent"]'), [], "negative control: a different value");
    assert.equal(port.tree.query(root, "button"), button, "first in document order");
    assert.equal(port.tree.query(root, "table"), null);
  });

  it("ids, classes, universal, descendant combinator and case", () => {
    const { port, main, section, input, button } = page();
    const root = port.tree.documentRoot();
    const q = (s) => port.tree.queryAll(root, s);
    assert.deepEqual(q("#m"), [main]);
    assert.deepEqual(q(".a.b"), [main], "class list split on any ASCII whitespace");
    assert.deepEqual(q(".a.c"), []);
    assert.deepEqual(q("main section button"), [button]);
    assert.deepEqual(q("#m [data-on-commit]"), [input]);
    assert.deepEqual(q("section main"), [], "order matters");
    assert.deepEqual(q("MAIN"), [main], "type selectors are case-insensitive");
    assert.ok(q("*").includes(section));
    assert.deepEqual(q("[DATA-K=v]"), [section], "attribute names are lower-cased");
  });

  it("closest and query scope", () => {
    const { port, main, section, input } = page();
    assert.equal(port.tree.closest(input, "section"), section);
    assert.equal(port.tree.closest(input, "input"), input, "closest includes the node itself");
    assert.equal(port.tree.closest(input, "table"), null);
    assert.equal(port.tree.query(section, "section"), null, "query searches descendants only");
    assert.equal(port.tree.query(main, "main section"), section, "ancestors above the scope may match");
  });

  it("byTagName", () => {
    const { port, button, other } = page();
    assert.deepEqual(port.tree.byTagName(port.tree.documentRoot(), "BUTTON"), [button, other]);
  });
});

describe("refusals (CWE-20)", () => {
  const bad = [
    "",
    " ",
    ",",
    "a,",
    ",a",
    "a > b",
    "a + b",
    "a ~ b",
    "a:hover",
    "a::before",
    "[",
    "[x",
    "[x=]",
    '[x="unterminated]',
    '[x="a\\"b"]',
    "[x~=y]",
    "a#",
    "a.",
    "#1",
    "a b,",
    "a(b)",
    "a\u0000",
    "a[x]b",
  ];
  for (const selector of bad) {
    it(`refuses ${JSON.stringify(selector)}`, () => {
      assert.throws(() => parseSelector(selector, budget, "test"), DomInputError);
    });
  }
  it("refuses a non-string", () => {
    assert.throws(() => parseSelector(42, budget, "test"), DomInputError);
  });
});

describe("bounds (CWE-400, CWE-407, CWE-1333)", () => {
  it("length and part limits, at and past the limit", () => {
    const small = createDomBudget({ maxSelectorLength: 10, maxSelectorParts: 3 });
    assert.equal(parseSelector("a.b.c", small, "t").length, 1);
    assert.throws(() => parseSelector("a.b.c.d", small, "t"), (e) => e instanceof DomBudgetError && e.limit === "maxSelectorParts");
    assert.throws(() => parseSelector("a".repeat(11), small, "t"), (e) => e instanceof DomBudgetError && e.limit === "maxSelectorLength");
    assert.equal(parseSelector("a".repeat(10), small, "t").length, 1);
  });

  it("a hostile selector over a deep tree costs a bounded amount of work", () => {
    // A ReDoS-shaped selector for a backtracking matcher: many descendant
    // compounds that almost match. The matcher takes the nearest ancestor for
    // each compound and never backtracks.
    const depth = 400;
    const { port } = createRecordingDom({ budget });
    let node = port.tree.documentRoot();
    for (let i = 0; i < depth; i++) {
      const div = port.tree.create("div");
      port.tree.append(node, div);
      node = div;
    }
    const selector = Array(31).fill("div").join(" ") + " span";
    const started = performance.now();
    assert.deepEqual(port.tree.queryAll(port.tree.documentRoot(), selector), []);
    const all = port.tree.queryAll(port.tree.documentRoot(), Array(31).fill("div").join(" "));
    assert.equal(all.length, depth - 30);
    assert.ok(performance.now() - started < 5_000);
  });
});
