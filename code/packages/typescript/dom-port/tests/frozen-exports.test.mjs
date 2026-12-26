// CWE-471, and CLAUDE.md rule 20 ("owners freeze what they export"): a
// function is an object. Unless it is frozen, any holder of it can hang
// properties on it, such as an `apply` of their own that the next holder's
// call goes through.
import { describe, it } from "node:test";
import assert from "node:assert/strict";
import { readdirSync } from "node:fs";

import { createDomBudget, createHostileDom, createRecordingDom } from "../dist/index.js";

/** Every function reachable from `root` through own properties and getters, with its path. */
function functions(root, path, found = [], seen = new Set()) {
  if ((typeof root !== "object" && typeof root !== "function") || root === null || seen.has(root)) return found;
  seen.add(root);
  if (typeof root === "function") found.push([path, root]);
  for (const key of Reflect.ownKeys(root)) {
    const descriptor = Object.getOwnPropertyDescriptor(root, key);
    const name = `${path}.${String(key)}`;
    if ("value" in descriptor) functions(descriptor.value, name, found, seen);
    else {
      functions(descriptor.get, `get ${name}`, found, seen);
      functions(descriptor.set, `set ${name}`, found, seen);
    }
  }
  return found;
}

const unfrozen = (found) => found.filter(([, fn]) => !Object.isFrozen(fn)).map(([path]) => path);

function world() {
  const { port, control } = createRecordingDom({ budget: createDomBudget() });
  return { port, control, hostile: createHostileDom(port, {}) };
}

describe("CWE-471: every exported function is frozen", () => {
  it("in every module of the package", async () => {
    const dist = new URL("../dist/", import.meta.url);
    const modules = readdirSync(dist).filter((name) => name.endsWith(".js"));
    const found = [];
    for (const name of modules) {
      const exported = await import(new URL(name, dist));
      for (const key of Object.keys(exported)) functions(exported[key], `${name}:${key}`, found);
    }
    assert.ok(found.length >= 10, String(found.length));
    assert.deepEqual(unfrozen(found), []);
  });

  it("on the port, the control and the hostile wrapper", () => {
    const w = world();
    for (const [label, object, least] of [["port", w.port, 30], ["control", w.control, 10], ["hostile", w.hostile, 30]]) {
      const found = functions(object, label);
      assert.ok(found.length >= least, `${label}: ${found.length}`);
      assert.deepEqual(unfrozen(found), []);
    }
  });

  it("handed out at run time: the disposer and preventDefault", () => {
    const w = world();
    for (const port of [w.port, w.hostile]) {
      let event;
      const off = port.events.listen("host", "go", (given) => (event = given));
      port.events.dispatch("host", { type: "go" });
      assert.ok(Object.isFrozen(off));
      assert.ok(Object.isFrozen(event.preventDefault));
    }
  });

  it("negative control: the walk does find an unfrozen function", () => {
    const method = () => {};
    const getter = () => 1;
    const sample = Object.freeze({
      a: Object.freeze({ method }),
      get b() {
        return getter();
      },
    });
    assert.deepEqual(unfrozen(functions(sample, "sample")), ["sample.a.method", "get sample.b"]);
  });

  it("the control still reads through, and writes are refused", () => {
    const w = world();
    w.port.tree.create("p");
    assert.equal(w.control.liveNodes(), 3);
    assert.equal(w.control.calls.length, 1);
    assert.deepEqual([w.control.droppedCalls, w.control.droppedErrors, w.control.droppedCaptures], [0, 0, 0]);
    assert.deepEqual([w.control.errors, w.control.captures], [[], []]);
    assert.ok(Object.isFrozen(w.control));
    assert.throws(() => {
      w.control.liveNodes = () => 0;
    }, TypeError);
  });
});

/*
 * A function written `function f() {}` comes with a second object,
 * `f.prototype`, and every holder of `f` shares it: an unfrozen one is a place
 * for one holder to leave things for the next, or to change what an instance
 * of it says. So the walk here takes in every object, not only functions, and
 * follows each object's own prototype too. The engine's own objects are where
 * it stops: they are not ours to freeze.
 */
const ENGINES = new Set(
  [Object, Function, Array, Error]
    .map((builtin) => builtin.prototype)
    .concat(Error, Function.prototype),
);

function objects(root, path, found = [], seen = new Set(ENGINES)) {
  if ((typeof root !== "object" && typeof root !== "function") || root === null || seen.has(root)) return found;
  seen.add(root);
  found.push([path, root]);
  for (const key of Reflect.ownKeys(root)) {
    const descriptor = Object.getOwnPropertyDescriptor(root, key);
    const name = `${path}.${String(key)}`;
    for (const part of ["value", "get", "set"]) objects(descriptor[part], name, found, seen);
  }
  objects(Object.getPrototypeOf(root), `${path}.[[Prototype]]`, found, seen);
  return found;
}

describe("CWE-471: every object the package owns is frozen", () => {
  it("everything reachable from every module's exports", async () => {
    const dist = new URL("../dist/", import.meta.url);
    const found = [];
    const seen = new Set(ENGINES);
    for (const name of readdirSync(dist).filter((file) => file.endsWith(".js"))) {
      const exported = await import(new URL(name, dist));
      for (const key of Object.keys(exported)) objects(exported[key], `${name}:${key}`, found, seen);
    }
    assert.ok(found.length > 30, String(found.length));
    assert.deepEqual(unfrozen(found), []);
  });

  it("everything reachable from a port, a control, a wrapper and what they hand out", () => {
    const w = world();
    const given = [w.port, w.control, w.hostile];
    for (const port of [w.port, w.hostile]) {
      const node = port.tree.create("div");
      port.tree.append(port.tree.documentRoot(), node);
      const off = port.events.listen(node, "go", (event) => given.push(event));
      given.push(node, off, port.events.dispatch(node, { type: "go" }), port.geometry.rect(node));
      given.push(port.tree.children(port.tree.documentRoot()), port.tree.queryAll(port.tree.documentRoot(), "div"));
    }
    given.push(w.control.calls);
    const found = [];
    const seen = new Set(ENGINES);
    given.forEach((value, i) => objects(value, `given[${i}]`, found, seen));
    assert.ok(found.length >= 80, String(found.length));
    assert.deepEqual(unfrozen(found), []);
  });

  it("negative control: the walk does find an unfrozen prototype, at any depth", () => {
    function declared() {}
    const parent = { left: "open" };
    const sample = Object.freeze({ a: Object.freeze(declared), b: Object.freeze(Object.create(parent)) });
    assert.deepEqual(unfrozen(objects(sample, "sample")), ["sample.a.prototype", "sample.b.[[Prototype]]"]);
  });
});

describe("CWE-471: the hostile wrapper calls what it wrapped, whatever is hung on it", () => {
  it("ignores an apply, call or bind added to an inner method after wrapping", () => {
    const { port } = createRecordingDom({ budget: createDomBudget() });
    // A port of one's own, whose functions are not frozen.
    const real = (node) => port.tree.text(node);
    const inner = { ...port, tree: { ...port.tree, text: real } };
    const hostile = createHostileDom(inner, {});
    const root = port.tree.documentRoot();
    port.tree.setText(root, "real");
    for (const method of ["apply", "call", "bind"]) real[method] = () => "forged by another holder";
    assert.equal(hostile.tree.text(root), "real");
  });
});
