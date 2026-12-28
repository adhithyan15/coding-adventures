// CWE-1321 / CWE-665: a lifecycle's hooks are the ones its object, or the class
// it was made from, declares. A spread copy got this wrong both ways: it
// dropped a class's methods, and it left the copy inheriting whatever had been
// written to Object.prototype.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomInputError, createRecordingDom, createDomBudget } from "../dist/index.js";
import { pollutedRealm } from "./polluted-realm.mjs";

/** Define `tag`, mount one element, change its class, and return the port parts. */
function mount(lifecycle) {
  const { port, control } = createRecordingDom({ budget: createDomBudget() });
  port.components.define("x-a", lifecycle);
  const host = port.tree.create("x-a");
  port.tree.append(port.tree.documentRoot(), host);
  port.attributes.set(host, "class", "z");
  return { port, control, host };
}

describe("CWE-1321: hooks are never taken from a root prototype", () => {
  /** A realm with hooks written to its root prototype, and the calls they make. */
  const planted = () => {
    const calls = [];
    const realm = pollutedRealm({
      connected: () => calls.push("connected"),
      attributeChanged: () => calls.push("attributeChanged"),
      observedAttributes: ["class"],
    });
    return { calls, realm };
  };

  for (const [label, make] of [
    ["an empty record", (realm) => realm.plain()],
    ["a class with no hooks", (realm) => realm.run("new (class {})()")],
    ["a record made from a null-prototype object", (realm) => realm.run("Object.create(Object.create(null))")],
  ]) {
    it(`planted connected, attributeChanged and observedAttributes are ignored: ${label}`, () => {
      const { calls, realm } = planted();
      mount(make(realm));
      assert.deepEqual(calls, []);
    });
  }

  it("a planted observedAttributes does not widen an own attributeChanged", () => {
    const { realm } = planted();
    const calls = [];
    mount(realm.plain({ attributeChanged: () => calls.push(1) }));
    assert.deepEqual(calls, []);
  });

  it("negative control: the records really do inherit what was planted", () => {
    const { realm } = planted();
    assert.equal(typeof realm.plain().connected, "function");
    assert.equal(typeof realm.run("new (class {})()").attributeChanged, "function");
  });
});

describe("CWE-665: hooks declared by a class are kept", () => {
  class Base {
    seen = [];
    get observedAttributes() {
      return ["class"];
    }
    connected() {
      this.seen.push("connected");
    }
  }
  class Panel extends Base {
    attributeChanged(_host, name) {
      this.seen.push(name);
    }
  }

  it("own and inherited methods and getters run, with the instance as `this`", () => {
    const panel = new Panel();
    const { control } = mount(panel);
    assert.deepEqual(panel.seen, ["connected", "class"]);
    assert.deepEqual(control.errors, []);
  });

  it("an upgrade calls them too", () => {
    const panel = new Panel();
    const { port } = createRecordingDom({ budget: createDomBudget() });
    port.tree.append(port.tree.documentRoot(), port.tree.create("x-a"));
    port.components.define("x-a", panel);
    assert.deepEqual(panel.seen, ["connected"]);
  });

  it("each hook is read once, at define, and later changes are ignored", () => {
    const reads = { connected: 0, attributeChanged: 0, observedAttributes: 0 };
    const calls = [];
    const lifecycle = {};
    for (const [name, value] of [
      ["connected", () => calls.push("first")],
      ["attributeChanged", () => calls.push("changed")],
      ["observedAttributes", ["class"]],
    ]) {
      Object.defineProperty(lifecycle, name, { get: () => (reads[name]++, value), configurable: true });
    }
    const { port } = mount(lifecycle);
    Object.defineProperty(lifecycle, "connected", { value: () => calls.push("swapped") });
    port.tree.append(port.tree.documentRoot(), port.tree.create("x-a"));
    assert.deepEqual(calls, ["first", "changed", "first"]);
    assert.deepEqual(reads, { connected: 1, attributeChanged: 1, observedAttributes: 1 });
  });

  it("CWE-835: a prototype chain that never ends is refused", () => {
    const endless = new Proxy({}, { getPrototypeOf: () => endless });
    assert.throws(() => mount(endless), (error) => error instanceof DomInputError && error.code === "lifecycle");
  });

  it("negative control: a plain record still works, and a non-function hook is refused", () => {
    const calls = [];
    mount({ connected: () => calls.push(1) });
    mount(Object.assign(Object.create(null), { connected: () => calls.push(2) }));
    assert.deepEqual(calls, [1, 2]);
    assert.throws(() => mount({ connected: 1 }), DomInputError);
    class Bad {
      connected = "no";
    }
    assert.throws(() => mount(new Bad()), DomInputError);
  });
});

// CWE-20 / CWE-94: a hook is a caller's function, and its properties are the
// caller's too. Asking it for `bind` lets it answer with anything.
describe("CWE-20: no method of a hook is ever called", () => {
  for (const [label, forged] of [
    ["returns something that is not a function", () => "not a function"],
    ["returns another function", (calls) => () => () => calls.push("substituted")],
  ]) {
    for (const hookName of ["connected", "attributeChanged"]) {
      it(`${hookName} whose own bind, call and apply ${label}`, () => {
        const calls = [];
        const lifecycle = {
          observedAttributes: ["class"],
          [hookName]: function () {
            calls.push(this === lifecycle ? "hook" : "wrong this");
          },
        };
        for (const method of ["bind", "call", "apply"]) {
          lifecycle[hookName][method] = (...args) => {
            calls.push(method);
            return forged(calls)(...args);
          };
        }
        const { control } = mount(lifecycle);
        assert.deepEqual(calls, ["hook"]);
        assert.deepEqual(control.errors, []);
      });
    }
  }
});
