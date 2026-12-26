// CWE-20 / CWE-843 / CWE-79: a caller's collection is data, never code.
//
// `replaceChildren` and `components.define` take arrays from the caller. The
// port must not call a method of such a value (`map`, `includes`, the
// iterator): whatever that method returns never passed the handle check, so a
// forged "record" could enter the tree with a `script` name and an `onerror`
// attribute, uncounted by `maxNodes`.
import { sameNodes } from "./same-nodes.mjs";
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DomBudgetError,
  DomHandleError,
  DomInputError,
  createDomBudget,
  createRecordingDom,
} from "../dist/index.js";

function page(overrides) {
  const { port, control } = createRecordingDom({ budget: createDomBudget(overrides) });
  const root = port.tree.documentRoot();
  const list = port.tree.create("ul");
  port.tree.append(root, list);
  const old = port.tree.create("li");
  port.tree.append(list, old);
  const fresh = port.tree.create("li");
  return { port, control, root, list, old, fresh };
}

/** What an attacker wants in the tree: a record the port never made. */
const forged = () => ({
  handle: Object.freeze(Object.create(null)),
  kind: "element",
  name: "script",
  parent: null,
  children: [],
  attributes: new Map([["onerror", "alert(1)"]]),
  listeners: new Map(),
  shadow: null,
  host: null,
  retired: false,
});

/** The call must refuse with a typed error, or use only real handles. */
function refusedOrSafe(world, children, expected) {
  const { port, control, root, list } = world;
  const before = control.outline();
  const live = control.liveNodes();
  let error = null;
  try {
    port.tree.replaceChildren(list, children);
  } catch (caught) {
    error = caught;
  }
  if (error !== null) {
    assert.ok(
      error instanceof DomHandleError || error instanceof DomInputError || error instanceof DomBudgetError,
      `typed refusal, got ${error}`,
    );
    assert.equal(control.outline(), before, "a refused call changes nothing");
    assert.equal(control.liveNodes(), live);
  }
  assert.equal(expected === "refused", error !== null, `expected ${expected}`);
  assert.deepEqual(port.tree.queryAll(root, "script"), [], "no forged element is in the tree");
}

describe("CWE-20: replaceChildren never runs the caller's array methods", () => {
  it("CWE-79: an own `map` cannot smuggle a forged script element in", () => {
    const world = page();
    const children = [world.fresh];
    children.map = () => [forged()];
    refusedOrSafe(world, children, "safe");
    sameNodes(world.port.tree.children(world.list), [world.fresh]);
  });

  it("CWE-843: an Array subclass is refused", () => {
    const world = page();
    class Sneaky extends Array {
      map() {
        return [forged()];
      }
    }
    refusedOrSafe(world, Sneaky.from([world.fresh]), "refused");
  });

  it("CWE-20: an array-like object and an iterable are refused", () => {
    const world = page();
    refusedOrSafe(world, { length: 1, 0: world.fresh, map: () => [forged()] }, "refused");
    refusedOrSafe(world, new Set([world.fresh]), "refused");
  });

  it("CWE-20: an own iterator, `filter` and `forEach` are not used", () => {
    const world = page();
    const children = [world.fresh];
    for (const key of [Symbol.iterator, "filter", "forEach", "entries", "slice"]) {
      children[key] = () => {
        throw new Error(`the port called ${String(key)}`);
      };
    }
    refusedOrSafe(world, children, "safe");
  });

  it("CWE-770: a Proxy that lies about its length is refused", () => {
    for (const length of [1e9, -1, 1.5, Number.NaN, "1", 2 ** 60]) {
      const world = page({ maxNodes: 50 });
      const children = new Proxy([world.fresh], {
        get: (target, key) => (key === "length" ? length : Reflect.get(target, key)),
      });
      refusedOrSafe(world, children, "refused");
    }
  });

  it("CWE-20: a Proxy whose length is too long reads holes, and is refused", () => {
    const world = page();
    const children = new Proxy([world.fresh], {
      get: (target, key) => (key === "length" ? 3 : Reflect.get(target, key)),
    });
    refusedOrSafe(world, children, "refused");
  });

  it("CWE-20: a getter on an index is read once, and its value is checked", () => {
    const world = page();
    let reads = 0;
    const honest = [];
    Object.defineProperty(honest, 0, { get: () => (reads++ === 0 ? world.fresh : forged()) });
    refusedOrSafe(world, honest, "safe");
    assert.equal(reads, 1);

    const lying = [];
    Object.defineProperty(lying, 0, { get: forged });
    refusedOrSafe(page(), lying, "refused");
  });

  it("CWE-367: a getter that removes nodes while the array is read cannot resurrect them", () => {
    const world = page();
    const second = world.port.tree.create("li");
    const children = [world.fresh];
    Object.defineProperty(children, 1, {
      get: () => {
        world.port.tree.remove(world.fresh);
        return second;
      },
    });
    const live = world.control.liveNodes();
    assert.throws(() => world.port.tree.replaceChildren(world.list, children), DomHandleError);
    assert.equal(world.control.liveNodes(), live - 1, "only the getter's own removal happened");
    sameNodes(world.port.tree.children(world.list), [world.old]);
  });

  it("CWE-20: a sparse array is refused", () => {
    const world = page();
    const children = [world.fresh];
    children.length = 2;
    refusedOrSafe(world, children, "refused");
  });

  it("negative control: a plain array of real handles replaces the children", () => {
    const world = page({ maxNodes: 50 });
    const second = world.port.tree.create("li");
    world.port.tree.replaceChildren(world.list, Object.freeze([world.fresh, second]));
    sameNodes(world.port.tree.children(world.list), [world.fresh, second]);
    world.port.tree.replaceChildren(world.list, []);
    assert.deepEqual(world.port.tree.children(world.list), []);
  });
});

describe("CWE-20: component definitions are copied, not called", () => {
  const define = (world, lifecycle) => world.port.components.define("x-a", lifecycle);
  const make = (world) => {
    const node = world.port.tree.create("x-a");
    world.port.tree.append(world.root, node);
    return node;
  };

  it("CWE-843: `observedAttributes.includes` is never called", () => {
    const world = page();
    const observedAttributes = ["v"];
    observedAttributes.includes = () => {
      throw new Error("the port called includes");
    };
    const seen = [];
    define(world, { observedAttributes, attributeChanged: (_node, name) => seen.push(name) });
    const node = make(world);
    world.port.attributes.set(node, "v", "1");
    world.port.attributes.set(node, "w", "1");
    observedAttributes[1] = "w"; // a later change to the caller's array has no effect
    world.port.attributes.set(node, "w", "2");
    assert.deepEqual(seen, ["v"]);
    assert.deepEqual(world.control.errors, []);
  });

  it("CWE-20: observedAttributes must be a plain, bounded array of strings", () => {
    const refused = [
      [new Set(["v"]), DomInputError],
      [{ length: 1, 0: "v", includes: () => true }, DomInputError],
      [[1], DomInputError],
      [new Array(1), DomInputError],
      [Array(5).fill("v"), DomBudgetError],
    ];
    for (const [observedAttributes, type] of refused) {
      const world = page({ maxAttributesPerElement: 4 });
      assert.throws(() => define(world, { observedAttributes }), type);
      define(world, { observedAttributes: ["a", "b", "c", "d"] }); // the name is still free
    }
  });

  it("CWE-367: a lifecycle getter that defines the same tag cannot define it twice", () => {
    const world = page();
    const calls = [];
    const lifecycle = {
      get connected() {
        world.port.components.define("x-a", { connected: () => calls.push("inner") });
        return () => calls.push("outer");
      },
    };
    assert.throws(() => define(world, lifecycle), DomInputError);
    make(world);
    assert.deepEqual(calls, ["inner"]);
  });
});
