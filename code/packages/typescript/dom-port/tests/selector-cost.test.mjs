// CWE-407 / CWE-400: selector matching must stay linear, and must stay the
// same matching it always was.
//
// Three kinds of test:
//   1. timing: the two hostile shapes a review found, plus a growth check
//      (double the input, at most about 2.5 times the time);
//   2. a step budget, which is deterministic: no clock involved;
//   3. a differential test against a deliberately naive reference matcher.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomBudgetError, createDomBudget, createRecordingDom, matches, parseSelector } from "../dist/index.js";

const budget = createDomBudget();

/** One ancestor with a `bytes`-long class attribute above `kids` paragraphs. */
function classShape(bytes, kids) {
  const { port } = createRecordingDom({ budget });
  const top = port.tree.create("div");
  port.attributes.set(top, "class", "x ".repeat(bytes / 2));
  port.tree.append(port.tree.documentRoot(), top);
  for (let i = 0; i < kids; i++) port.tree.append(top, port.tree.create("p"));
  return port;
}

/** A chain of `depth` divs with `leaves` paragraphs at the bottom. */
function deepShape(depth, leaves, limits = budget) {
  const { port } = createRecordingDom({ budget: limits });
  let node = port.tree.documentRoot();
  for (let i = 0; i < depth; i++) {
    const div = port.tree.create("div");
    port.tree.append(node, div);
    node = div;
  }
  for (let i = 0; i < leaves; i++) port.tree.append(node, port.tree.create("p"));
  return { port, bottom: node };
}

/** The fastest of three runs, in milliseconds: the least noisy estimate. */
function time(work) {
  let best = Infinity;
  for (let i = 0; i < 3; i++) {
    const started = performance.now();
    work();
    best = Math.min(best, performance.now() - started);
  }
  return best;
}

/** Linear growth, with a floor so a slow or busy CI machine does not flake. */
function assertLinear(small, large, what) {
  assert.ok(large <= Math.max(2.5 * small, 250), `${what}: ${small.toFixed(0)}ms doubled to ${large.toFixed(0)}ms`);
}

describe("CWE-407: matching cost is linear", () => {
  it("CWE-407: a huge class attribute is not re-split for every descendant", () => {
    const run = (bytes, kids) => {
      const port = classShape(bytes, kids);
      return time(() => assert.equal(port.tree.queryAll(port.tree.documentRoot(), ".nomatch *").length, 0));
    };
    const small = run(512 * 1024, 100);
    const large = run(1024 * 1024, 200);
    assertLinear(small, large, "class shape");
    assert.ok(large < 1500, `1 MiB class over 200 children took ${large.toFixed(0)}ms`);
  });

  it("CWE-407: nor for every class in the selector that looks at it", () => {
    const port = classShape(1024 * 1024, 1);
    const run = (selector) =>
      time(() => assert.equal(port.tree.queryAll(port.tree.documentRoot(), selector).length, 1));
    const one = run(".x");
    const many = run(".x".repeat(31));
    assert.ok(many <= Math.max(2.5 * one, 250), `1 class ${one.toFixed(0)}ms, 31 classes ${many.toFixed(0)}ms`);
  });

  for (const [label, selector] of [
    ["2 parts", "[q] *"],
    ["32 parts", "[q] ".repeat(31) + "*"],
  ]) {
    it(`CWE-407: a deep tree with many leaves does not re-walk ancestors (${label})`, () => {
      const run = (depth, leaves) => {
        const { port } = deepShape(depth, leaves);
        return time(() => assert.equal(port.tree.queryAll(port.tree.documentRoot(), selector).length, 0));
      };
      const small = run(250, 2500);
      const large = run(500, 5000);
      assertLinear(small, large, "deep shape");
      assert.ok(large < 1500, `500 deep, 5000 leaves took ${large.toFixed(0)}ms`);
    });
  }
});

describe("CWE-400: selector matching has a step budget", () => {
  const limited = (maxSelectorSteps) => createDomBudget({ maxSelectorSteps });
  const overBudget = (error) => error instanceof DomBudgetError && error.limit === "maxSelectorSteps";

  it("CWE-407: queryAll needs O(nodes x parts) steps, not O(nodes x depth)", () => {
    // 101 elements in the chain and 500 leaves. Two compound tests per
    // element is ~1,200 steps; re-walking ancestors per leaf is over 50,000.
    const { port } = deepShape(100, 500, limited(1_300));
    assert.equal(port.tree.queryAll(port.tree.documentRoot(), "[q] *").length, 0);
    assert.equal(port.tree.query(port.tree.documentRoot(), "[q] *"), null);
  });

  it("CWE-400: queryAll, query and closest are refused past the budget", () => {
    const { port, bottom } = deepShape(20, 20, limited(10));
    const root = port.tree.documentRoot();
    assert.throws(() => port.tree.queryAll(root, "span"), overBudget);
    assert.throws(() => port.tree.query(root, "span"), overBudget);
    assert.throws(() => port.tree.closest(bottom, "span"), overBudget);
  });

  it("negative control: exactly enough steps is accepted, one fewer is refused", () => {
    // One compound, one test per descendant of the root: 4 divs + 6 leaves.
    const enough = deepShape(4, 6, limited(10)).port;
    assert.equal(enough.tree.queryAll(enough.tree.documentRoot(), "p").length, 6);
    const short = deepShape(4, 6, limited(9)).port;
    assert.throws(() => short.tree.queryAll(short.tree.documentRoot(), "p"), overBudget);
  });
});

describe("CWE-407: the fast matcher agrees with a naive reference", () => {
  /** A small seeded generator, so a failure can be replayed. */
  function random(seed) {
    let state = seed >>> 0;
    return (n) => {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
      return Math.floor((state / 2 ** 32) * n);
    };
  }

  /**
   * The reference: try every way of assigning ancestors to compounds. It is
   * exponential in the worst case and obviously right.
   */
  function naiveCompound(compound, el) {
    const classes = (el.attributes.get("class") ?? "").split(/[ \t\n\r\f]+/);
    return (
      (compound.name === null || compound.name === el.name) &&
      compound.ids.every((id) => el.attributes.get("id") === id) &&
      compound.classes.every((c) => classes.includes(c)) &&
      compound.attributes.every(
        (t) => el.attributes.has(t.name) && (t.value === null || el.attributes.get(t.name) === t.value),
      )
    );
  }
  function naiveFrom(complex, index, el) {
    if (index < 0) return true;
    for (let a = el; a !== null; a = a.parent) {
      if (naiveCompound(complex[index], a) && naiveFrom(complex, index - 1, a.parent)) return true;
    }
    return false;
  }
  const naive = (list, el) =>
    list.some((c) => naiveCompound(c[c.length - 1], el) && naiveFrom(c, c.length - 2, el.parent));

  const NAMES = ["div", "span", "p"];
  const WORDS = ["a", "b", "c"];

  function compoundText(next) {
    let out = [...NAMES, "*", ""][next(5)];
    const extras = next(3) + (out === "" ? 1 : 0);
    for (let i = 0; i < extras; i++) {
      const word = WORDS[next(3)];
      out += [`#${word}`, `.${word}`, `[data-${word}]`, `[data-${word}=${WORDS[next(3)]}]`][next(4)];
    }
    return out;
  }
  const selectorText = (next) =>
    Array.from({ length: 1 + next(3) }, () =>
      Array.from({ length: 1 + next(4) }, () => compoundText(next)).join(" "),
    ).join(", ");

  it("queryAll, query and closest match on 400 random trees", () => {
    let hits = 0;
    for (let seed = 1; seed <= 400; seed++) {
      const next = random(seed);
      const { port } = createRecordingDom({ budget });
      const { tree, attributes } = port;
      const body = { handle: tree.documentRoot(), name: "body", attributes: new Map(), parent: null, children: [] };
      const all = [body];
      const scopes = [body];
      const add = (host) => {
        const name = NAMES[next(3)];
        const model = { handle: tree.create(name), name, attributes: new Map(), parent: null, children: [] };
        for (const [key, chance] of [["id", 2], ["class", 1], ["data-a", 3], ["data-b", 3], ["data-c", 3]]) {
          if (next(chance) !== 0) continue;
          const value = key === "class" ? `${WORDS[next(3)]}\t ${WORDS[next(3)]}` : WORDS[next(3)];
          attributes.set(model.handle, key, value);
          model.attributes.set(key, value);
        }
        tree.append(host.handle, model.handle);
        // A shadow root ends the ancestor chain: its children have no parent element.
        model.parent = host.shadow ? null : host;
        host.children.push(model);
        all.push(model);
        scopes.push(model);
        return model;
      };
      for (let i = 0; i < 14; i++) add(scopes[next(scopes.length)]);
      const host = all[next(all.length)];
      const shadow = { handle: port.components.attachShadow(host.handle), children: [], shadow: true };
      scopes.push(shadow);
      for (let i = 0; i < 4; i++) add(scopes[next(2) === 0 ? scopes.indexOf(shadow) : scopes.length - 1]);

      /** Light-tree descendants in document order. */
      const descendants = (scope) => scope.children.flatMap((c) => [c, ...descendants(c)]);
      for (let q = 0; q < 8; q++) {
        const text = selectorText(next);
        const list = parseSelector(text, budget, "test");
        const scope = scopes[next(scopes.length)];
        const expected = descendants(scope).filter((el) => naive(list, el)).map((el) => el.handle);
        hits += expected.length;
        const got = tree.queryAll(scope.handle, text);
        assert.equal(got.length, expected.length, `seed ${seed}: queryAll ${text}`);
        got.forEach((handle, i) => assert.equal(handle, expected[i], `seed ${seed}: order ${text}`));
        assert.equal(tree.query(scope.handle, text), expected[0] ?? null, `seed ${seed}: query ${text}`);

        const node = all[next(all.length)];
        let nearest = node;
        while (nearest !== null && !naive(list, nearest)) nearest = nearest.parent;
        assert.equal(tree.closest(node.handle, text), nearest?.handle ?? null, `seed ${seed}: closest ${text}`);
      }
    }
    assert.ok(hits > 500, `the corpus is not vacuous: ${hits} matches`);
  });

  it("CWE-407: the cached class list follows the class attribute", () => {
    const { port } = createRecordingDom({ budget });
    const div = port.tree.create("div");
    port.tree.append(port.tree.documentRoot(), div);
    const found = (selector) => port.tree.queryAll(port.tree.documentRoot(), selector).length;
    port.attributes.set(div, "class", "old");
    assert.equal(found(".old"), 1);
    port.attributes.set(div, "class", "new");
    assert.deepEqual([found(".old"), found(".new")], [0, 1], "set invalidates");
    port.attributes.remove(div, "class");
    assert.equal(found(".new"), 0, "remove invalidates");
  });
});

describe("matches: one element against a parsed list", () => {
  /** A caller's own element view, without the optional class cache. */
  const element = (name, attributes, parentElement = null) => ({
    name,
    parentElement,
    attribute: (key) => attributes[key] ?? null,
  });
  const main = element("main", { class: "a\n b" });
  const button = element("button", {}, element("div", {}, main));
  const match = (selector, el) => matches(parseSelector(selector, budget, "test"), el);

  it("walks ancestors and splits the class attribute itself", () => {
    assert.ok(match("main.a.b button", button));
    assert.ok(match("span, main button", button));
    assert.ok(match("main.b", main));
    assert.ok(!match("main.c button", button));
    assert.ok(!match("button main", main));
    assert.ok(!match(".a", element("p", {})), "no class attribute");
  });
});
