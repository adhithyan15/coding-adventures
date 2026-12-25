// CWE-407 / CWE-400: selector matching must stay linear, and must stay the
// same matching it always was.
//
// Three kinds of test, none of which reads a clock:
//   1. the hostile shapes a review found, measured in counted work;
//   2. the step budget that stops a query;
//   3. a differential test against a deliberately naive reference matcher.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomBudgetError, createDomBudget, createRecordingDom } from "../dist/index.js";
import { hasClassToken, parseSelector } from "../dist/selector.js";

const budget = createDomBudget();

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

const overBudget = (error) => error instanceof DomBudgetError && error.limit === "maxSelectorSteps";

/*
 * No clocks here. Work is counted: compound tests by the step budget, and
 * class scanning is charged to the same budget.
 */
describe("CWE-407: matching cost is linear", () => {
  const deep = (depth, leaves, selector, maxSelectorSteps) => {
    const { port } = deepShape(depth, leaves, createDomBudget({ maxSelectorSteps }));
    return port.tree.queryAll(port.tree.documentRoot(), selector).length;
  };

  for (const [label, selector, found] of [
    ["2 parts, progressing at the top", "div p", (_d, l) => l],
    ["2 parts, never progressing", "[q] *", () => 0],
    ["32 parts, progressing all the way down", "div ".repeat(31) + "p", (_d, l) => l],
  ]) {
    it(`CWE-407: a deep tree with many leaves costs at most 2 steps an element (${label})`, () => {
      for (const [depth, leaves] of [
        [250, 2500],
        [500, 5000],
      ]) {
        // Re-walking each leaf's ancestors would take depth x leaves steps.
        const enough = 2 * (depth + leaves + 1);
        assert.equal(deep(depth, leaves, selector, enough), found(depth, leaves));
      }
    });
  }

  it("negative control: the steps really are counted", () => {
    assert.throws(() => deep(250, 2500, "div p", 2500), overBudget);
  });

});

/*
 * CWE-770 / CWE-400. Caching one split Set per element turned one shared 1 MiB
 * string into about 9 MiB per element (+5.8 GiB for 600 elements). Nothing is
 * cached now: a class value is scanned where it lies, and every 64 characters
 * scanned cost one more, on top of
 * one for the scan itself. Counted in steps, so no clock and no heap reading.
 */
describe("CWE-770: class matching keeps nothing and is charged by length", () => {
  const LENGTH = 128 * 1024; // long enough; the whole 1 MiB is slow under coverage
  const shared = "x ".repeat(LENGTH / 2);
  const elements = (count, maxSelectorSteps) => {
    const { port } = createRecordingDom({ budget: createDomBudget({ maxSelectorSteps }) });
    const host = port.tree.create("div");
    port.tree.append(port.tree.documentRoot(), host);
    for (let i = 0; i < count; i++) {
      const p = port.tree.create("p");
      port.attributes.set(p, "class", shared);
      port.tree.append(host, p);
    }
    return { port, host };
  };
  const overBudget = (error) => error instanceof DomBudgetError && error.limit === "maxSelectorSteps";

  it("CWE-400: a huge class shared by many elements is refused by the step budget", () => {
    const { port, host } = elements(600, 1_000_000);
    assert.throws(() => port.tree.queryAll(host, ".nomatch"), overBudget);
    assert.throws(() => port.tree.query(host, ".nomatch"), overBudget);
  });

  it("each scan costs one step, and one per 64 characters, every time: nothing is cached", () => {
    // One compound test and one scan per element.
    const exact = 8 * (1 + 1 + LENGTH / 64);
    const enough = elements(8, exact);
    for (let i = 0; i < 3; i++) assert.equal(enough.port.tree.queryAll(enough.host, ".x").length, 8);
    const short = elements(8, exact - 1);
    assert.throws(() => short.port.tree.queryAll(short.host, ".x"), overBudget);
    // Two classes in one compound are two scans.
    assert.throws(() => enough.port.tree.queryAll(enough.host, ".x.x"), overBudget);
  });

  it("a value under 64 characters is still charged for being scanned", () => {
    // 63 characters, two class tests: one step for the compound, one a scan.
    const value = `${"y".repeat(31)} ${"x".repeat(31)}`;
    const selector = `.${"x".repeat(31)}.${"y".repeat(31)}`;
    const world = (maxSelectorSteps) => {
      const { port } = createRecordingDom({ budget: createDomBudget({ maxSelectorSteps }) });
      const div = port.tree.create("div");
      port.attributes.set(div, "class", value);
      port.tree.append(port.tree.documentRoot(), div);
      return () => port.tree.queryAll(port.tree.documentRoot(), selector).length;
    };
    assert.equal(world(3)(), 1);
    assert.throws(world(2), overBudget);
  });

  it("negative control: ordinary class lists match", () => {
    const { port } = createRecordingDom({ budget: createDomBudget({ maxSelectorSteps: 3 }) });
    const div = port.tree.create("div");
    port.attributes.set(div, "class", " btn\tbtn-primary\n active ");
    port.tree.append(port.tree.documentRoot(), div);
    const found = (selector) => port.tree.queryAll(port.tree.documentRoot(), selector).length;
    for (const selector of [".btn", ".btn-primary", ".active", ".active.btn"]) {
      assert.equal(found(selector), 1, selector);
    }
    for (const selector of [".bt", ".tn", ".primary", ".btn-primary-x"]) assert.equal(found(selector), 0, selector);
  });

  it("a name is found only as a whole word, also after a partial hit", () => {
    const { port } = createRecordingDom({ budget });
    const div = port.tree.create("div");
    port.tree.append(port.tree.documentRoot(), div);
    const has = (value, name) => {
      port.attributes.set(div, "class", value);
      return port.tree.queryAll(port.tree.documentRoot(), `.${name}`).length === 1;
    };
    assert.ok(has("aaa aa", "aa"));
    assert.ok(has("xab ab", "ab"));
    assert.ok(has("abab\fab\rz", "ab"));
    assert.ok(!has("aaa", "aa"));
    assert.ok(!has("xab abx", "ab"));
    assert.ok(!has("", "a"));
  });

  it("CWE-407: looking for one class compares each character at most once", () => {
    // A `String` that adds up how many characters each search may compare.
    class Counted extends String {
      compared = 0;
      indexOf(wanted, from) {
        this.compared += wanted.length;
        return super.indexOf(wanted, from);
      }
      startsWith(wanted, from) {
        this.compared += wanted.length;
        return super.startsWith(wanted, from);
      }
    }
    for (const text of ["a".repeat(5000), `${"a".repeat(99)} `.repeat(50), `${"a".repeat(101)} `.repeat(50)]) {
      const value = new Counted(text);
      assert.equal(hasClassToken(value, "a".repeat(100)), false);
      assert.ok(value.compared <= value.length, `${value.compared} compared in ${value.length}`);
    }
  });

  it("CWE-407: a changed class is what matches next", () => {
    const { port } = createRecordingDom({ budget });
    const div = port.tree.create("div");
    port.tree.append(port.tree.documentRoot(), div);
    const found = (selector) => port.tree.queryAll(port.tree.documentRoot(), selector).length;
    port.attributes.set(div, "class", "old");
    assert.equal(found(".old"), 1);
    port.attributes.set(div, "class", "new");
    assert.deepEqual([found(".old"), found(".new")], [0, 1]);
    port.attributes.remove(div, "class");
    assert.equal(found(".new"), 0);
  });
});

describe("CWE-400: selector matching has a step budget", () => {
  const limited = (maxSelectorSteps) => createDomBudget({ maxSelectorSteps });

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
});
