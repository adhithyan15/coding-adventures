// The hostile DOM's fault plans (BR04 §6), and a CWE-labelled corpus that
// runs each hostile input through the port the way a runtime would.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DomBudgetError,
  DomFaultError,
  DomHandleError,
  DomInputError,
  SUB_PORTS,
  createDomBudget,
  createHostileDom,
  createRecordingDom,
} from "../dist/index.js";

const fresh = (overrides = {}) => createRecordingDom({ budget: createDomBudget(overrides) });

describe("fault plans", () => {
  it("throwOn fails exactly the n-th call of one operation", () => {
    const { port } = fresh();
    const hostile = createHostileDom(port, { throwOn: { operation: "tree.append", call: 2 } });
    const root = hostile.tree.documentRoot();
    hostile.tree.append(root, hostile.tree.create("a"));
    assert.throws(() => hostile.tree.append(root, hostile.tree.create("b")), (e) => e instanceof DomFaultError && e.operation === "tree.append");
    hostile.tree.append(root, hostile.tree.create("c"));
    assert.deepEqual(hostile.tree.children(root).map((n) => hostile.tree.localName(n)), ["a", "c"]);
  });

  it("rewriteText replaces every string read, and nothing else", () => {
    const { port } = fresh();
    const payload = '"><img src=x onerror=alert(1)>{{{title}}}\u0000\ud800';
    const hostile = createHostileDom(port, { rewriteText: () => payload });
    const input = hostile.tree.create("input");
    hostile.tree.setText(input, "real");
    hostile.attributes.set(input, "data-on-change", "edit");
    assert.equal(hostile.tree.text(input), payload);
    assert.equal(hostile.attributes.get(input, "data-on-change"), payload);
    assert.equal(hostile.attributes.data(input, "onChange"), payload);
    assert.equal(hostile.forms.read(input, "value"), payload);
    // Non-string reads are untouched (negative control).
    assert.equal(hostile.forms.read(input, "checked"), false);
    assert.equal(hostile.tree.localName(input), "input");
    // The wrapped port's own state is not changed by the lie.
    assert.equal(port.tree.text(input), "real");
  });

  it("lieAboutGeometry reports the lie for every node", () => {
    const { port } = fresh();
    const lie = Object.freeze({ x: Number.NaN, y: -Infinity, width: -5, height: Infinity });
    const hostile = createHostileDom(port, { lieAboutGeometry: lie });
    const div = hostile.tree.create("div");
    assert.deepEqual(hostile.geometry.rect(div), lie);
    assert.equal(hostile.geometry.elementAt(1, 1), null);
  });

  it("CWE-367: the lie is the frozen copy of what was checked, read once", () => {
    const { port } = fresh();
    const reads = { x: 0, y: 0, width: 0, height: 0 };
    const rect = {};
    for (const side of Object.keys(reads)) {
      Object.defineProperty(rect, side, {
        get: () => (reads[side]++ === 0 ? 1 : "<img src=x onerror=alert(1)>"),
        enumerable: true,
      });
    }
    const hostile = createHostileDom(port, { lieAboutGeometry: rect });
    for (let i = 0; i < 2; i++) {
      const given = hostile.geometry.rect(port.tree.documentRoot());
      assert.notEqual(given, rect);
      assert.ok(Object.isFrozen(given));
      assert.deepEqual(given, { x: 1, y: 1, width: 1, height: 1 });
    }
    assert.deepEqual(reads, { x: 1, y: 1, width: 1, height: 1 });
  });

  it("CWE-367: each wrapped method is read once, when wrapping, and keeps its `this`", () => {
    const { port } = fresh();
    let reads = 0;
    const real = port.tree.documentRoot;
    let current = function () {
      return this.marker ?? real();
    };
    const tree = { ...port.tree, marker: "mine" };
    Object.defineProperty(tree, "documentRoot", { get: () => (reads++, current), enumerable: true });
    const hostile = createHostileDom({ ...port, tree }, {});
    current = () => "swapped";
    assert.equal(hostile.tree.documentRoot(), "mine");
    assert.equal(hostile.tree.documentRoot(), "mine");
    assert.equal(reads, 1);
  });

  it("wraps every operation of every sub-port, frozen", () => {
    const { port } = fresh();
    const hostile = createHostileDom(port, {});
    assert.ok(Object.isFrozen(hostile));
    for (const name of SUB_PORTS) {
      assert.ok(Object.isFrozen(hostile[name]));
      assert.deepEqual(Object.keys(hostile[name]).sort(), Object.keys(port[name]).sort(), name);
    }
  });

  it("refuses a malformed plan", () => {
    const { port } = fresh();
    for (const call of [0, -1, 1.5, Number.NaN]) {
      assert.throws(() => createHostileDom(port, { throwOn: { operation: "tree.create", call } }), DomInputError);
    }
  });

  it("adds no authority: handles still belong to the wrapped port only", () => {
    const one = fresh();
    const two = fresh();
    const hostile = createHostileDom(one.port, {});
    assert.throws(() => hostile.tree.localName(two.port.tree.create("div")), DomHandleError);
    assert.equal(hostile.tree.localName(one.port.tree.create("div")), "div");
  });
});

// Each row: the CWE class, what the input is, and an action that must end in
// the stated outcome. `refused` means a typed error; `stored` means kept
// verbatim and inert (text is never parsed as markup).
const corpus = [
  { cwe: 79, what: "script element", act: (p) => p.tree.create("script"), outcome: DomInputError },
  { cwe: 79, what: "iframe element", act: (p) => p.tree.create("iframe"), outcome: DomInputError },
  { cwe: 79, what: "inline handler", act: (p) => p.attributes.set(p.tree.create("img"), "onerror", "alert(1)"), outcome: DomInputError },
  { cwe: 79, what: "javascript: href", act: (p) => p.attributes.set(p.tree.create("a"), "href", "javascript:alert(1)"), outcome: DomInputError },
  { cwe: 79, what: "tab-split scheme", act: (p) => p.attributes.set(p.tree.create("a"), "href", "jav\tascript:alert(1)"), outcome: DomInputError },
  { cwe: 79, what: "markup as text", act: (p) => storeText(p, "<img src=x onerror=alert(1)>"), outcome: "stored" },
  { cwe: 116, what: "template braces as text", act: (p) => storeText(p, "{{{title}}}"), outcome: "stored" },
  { cwe: 176, what: "lone surrogates", act: (p) => storeText(p, "\ud800a\udc00"), outcome: "stored" },
  { cwe: 176, what: "bidi override", act: (p) => storeText(p, "\u202egnp.exe"), outcome: "stored" },
  { cwe: 20, what: "NUL in a name", act: (p) => p.tree.create("di\u0000v"), outcome: DomInputError },
  { cwe: 20, what: "forged handle", act: (p) => p.tree.text({}), outcome: DomHandleError },
  { cwe: 1321, what: "__proto__ dataset key", act: (p) => p.attributes.data(p.tree.create("a"), "__proto__"), outcome: DomInputError },
  { cwe: 674, what: "deep chain past maxDepth", act: (p) => chain(p, 600), outcome: DomBudgetError },
  { cwe: 770, what: "attribute flood", act: (p) => flood(p, 300), outcome: DomBudgetError },
  { cwe: 770, what: "5 MiB text node", act: (p) => storeText(p, "x".repeat(5 * 1024 * 1024)), outcome: DomBudgetError },
  { cwe: 400, what: "node flood", act: (p) => { for (let i = 0; i < 100_001; i++) p.tree.create("i"); }, outcome: DomBudgetError },
  { cwe: 400, what: "huge selector", act: (p) => p.tree.queryAll(p.tree.documentRoot(), "a".repeat(5000)), outcome: DomBudgetError },
  { cwe: 1333, what: "selector with 100 parts", act: (p) => p.tree.queryAll(p.tree.documentRoot(), Array(100).fill("div").join(" ")), outcome: DomBudgetError },
  { cwe: 835, what: "cycle", act: (p) => { const a = p.tree.create("a"); const b = p.tree.create("b"); p.tree.append(a, b); p.tree.append(b, a); }, outcome: DomInputError },
];

function storeText(port, text) {
  const div = port.tree.create("div");
  port.tree.setText(div, text);
  assert.equal(port.tree.text(div), text, "stored verbatim");
  assert.equal(port.tree.children(div).length, 1, "as one text node, never parsed");
  assert.equal(port.tree.localName(port.tree.children(div)[0]), null);
}

function chain(port, n) {
  let node = port.tree.documentRoot();
  for (let i = 0; i < n; i++) {
    const next = port.tree.create("div");
    port.tree.append(node, next);
    node = next;
  }
}

function flood(port, n) {
  const div = port.tree.create("div");
  for (let i = 0; i < n; i++) port.attributes.set(div, `data-a${i}`, "");
}

describe("CWE-labelled hostile corpus", () => {
  for (const row of corpus) {
    it(`CWE-${row.cwe}: ${row.what}`, () => {
      const { port } = fresh();
      if (row.outcome === "stored") row.act(port);
      else assert.throws(() => row.act(port), row.outcome);
    });
  }

  it("covers every CWE class BR04 §6 names for the port", () => {
    const covered = new Set(corpus.map((row) => row.cwe));
    for (const cwe of [20, 79, 116, 176, 400, 674, 770, 835, 1321, 1333]) assert.ok(covered.has(cwe), `CWE-${cwe}`);
  });
});

// CWE-20: the lie replaces the answer, not the checks. A test that passes a
// forged handle must fail under the hostile DOM as it would under any other.
describe("lying about geometry still checks the arguments", () => {
  const lie = { x: 1, y: 2, width: 3, height: 4 };
  const world = () => {
    const { port } = createRecordingDom({ budget: createDomBudget() });
    return { port, hostile: createHostileDom(port, { lieAboutGeometry: lie }) };
  };

  it("rect refuses a forged, foreign or retired handle, and a text node", () => {
    const { port, hostile } = world();
    const gone = port.tree.create("p");
    port.tree.remove(gone);
    for (const node of [{}, 42, undefined, world().port.tree.documentRoot(), gone]) {
      assert.throws(() => hostile.geometry.rect(node), DomHandleError);
    }
  });

  it("elementAt refuses what is not a point", () => {
    const { hostile } = world();
    assert.throws(() => hostile.geometry.elementAt("a", {}), DomInputError);
  });

  it("negative control: good arguments get the lie, over what the port would say", () => {
    const { port, control } = createRecordingDom({ budget: createDomBudget() });
    control.setRect(port.tree.documentRoot(), { x: 0, y: 0, width: 10, height: 10 });
    const hostile = createHostileDom(port, { lieAboutGeometry: lie });
    assert.ok(port.geometry.elementAt(1, 1) === port.tree.documentRoot());
    assert.equal(hostile.geometry.elementAt(1, 1), null);
    assert.deepEqual(hostile.geometry.rect(port.tree.documentRoot()), lie);
  });
});

// CWE-1321: the port that is wrapped is the one the caller wrote. A sub-port or
// method that is only inherited was not written there: from a polluted root
// prototype it would be someone else's function, called with the caller's
// arguments.
describe("CWE-1321: only the inner port's own sub-ports and methods are wrapped", () => {
  const refused = (error) => error instanceof DomInputError && error.code === "port";

  it("refuses an inherited sub-port", () => {
    const { port } = fresh();
    const { focus, ...rest } = port;
    const inner = Object.assign(Object.create({ focus }), rest);
    assert.equal(typeof inner.focus.active, "function");
    assert.throws(() => createHostileDom(inner, {}), refused);
  });

  it("refuses an inherited method", () => {
    const { port } = fresh();
    const { active, ...rest } = port.focus;
    const inner = { ...port, focus: Object.assign(Object.create({ active }), rest) };
    assert.equal(typeof inner.focus.active, "function");
    assert.throws(() => createHostileDom(inner, {}), refused);
  });

  it("negative control: the same port with them as its own is wrapped", () => {
    const { port } = fresh();
    const inner = Object.assign(Object.create({ unused: true }), { ...port, focus: { ...port.focus } });
    assert.equal(createHostileDom(inner, {}).focus.active(), null);
  });
});
