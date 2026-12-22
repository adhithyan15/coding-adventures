// CWE-1321: every place the package writes a property under a computed key.
//
// | site | key comes from | object |
// |---|---|---|
// | budget.ts checkDomBudget `own[key]` | the list of budget names | null prototype |
// | budget.ts freezeChecked `result[key]` (two) | the same list | null prototype |
// | hostile.ts `out[method]` | the method allowlist | null prototype |
// | hostile.ts `wrapped[portName]` | SUB_PORTS | null prototype |
// | recording.ts `record.form[field]` (two) | literal `case` labels | null prototype |
//
// Attribute names, event types and component tags are Map keys, not properties.
// Each site is given `__proto__`, `constructor` and `prototype`.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DEFAULT_DOM_BUDGET,
  DomInputError,
  DomHandleError,
  SUB_PORTS,
  attenuateBudget,
  createDomBudget,
  createHostileDom,
  createRecordingDom,
} from "../dist/index.js";

const KEYS = ["__proto__", "constructor", "prototype"];
/** An object with `key` as its own property, `__proto__` included. */
const own = (key, value, base = {}) =>
  Object.defineProperty({ ...base }, key, { value, enumerable: true, configurable: true });

const SHARED = Object.freeze([Object.prototype, Function.prototype, Array.prototype, Map.prototype]);

/** Run `work` and check no shared prototype gained or changed a property. */
function untouched(work, shared = SHARED) {
  const shape = () => shared.map((o) => Reflect.ownKeys(o).map((k) => [k, Object.getOwnPropertyDescriptor(o, k).value]));
  const before = shape();
  work();
  assert.deepEqual(shape(), before);
  assert.equal({}.polluted, undefined);
}

const world = () => createRecordingDom({ budget: createDomBudget() });
const hostileValue = { polluted: true };

describe("CWE-1321: budget sites", () => {
  for (const key of KEYS) {
    it(`${key} is refused as a limit name, in every budget function`, () => {
      untouched(() => {
        // A legal-looking value too, so it is the name that is refused.
        for (const value of [hostileValue, 5]) {
          const bad = own(key, value);
          assert.throws(() => createDomBudget(bad), DomInputError);
          assert.throws(() => attenuateBudget(DEFAULT_DOM_BUDGET, bad), DomInputError);
        }
        const base = own(key, hostileValue, DEFAULT_DOM_BUDGET);
        assert.throws(() => attenuateBudget(base, {}), DomInputError);
        assert.throws(() => createRecordingDom({ budget: base }), DomInputError);
      });
    });
  }

  it("a budget has a null prototype (negative control: it still has its limits)", () => {
    for (const budget of [createDomBudget(), attenuateBudget(DEFAULT_DOM_BUDGET, {})]) {
      assert.equal(Object.getPrototypeOf(budget), null);
      assert.equal(budget.maxDepth, 512);
    }
  });
});

describe("CWE-1321: the hostile wrapper's sites", () => {
  for (const key of KEYS) {
    it(`an inner port's extra ${key} method or sub-port is not copied`, () => {
      untouched(() => {
        const { port } = world();
        const inner = own(key, hostileValue, port);
        for (const sub of SUB_PORTS) inner[sub] = own(key, () => "polluted", port[sub]);
        const hostile = createHostileDom(inner, {});
        assert.deepEqual(Object.keys(hostile), [...SUB_PORTS]);
        for (const sub of SUB_PORTS) {
          assert.deepEqual(Object.keys(hostile[sub]), Object.keys(port[sub]), sub);
          assert.equal(Object.getPrototypeOf(hostile[sub]), null);
        }
        assert.equal(Object.getPrototypeOf(hostile), null);
      });
    });
  }

  it("a hostile operation name in the plan matches nothing", () => {
    for (const operation of KEYS) {
      untouched(() => {
        const hostile = createHostileDom(world().port, { throwOn: { operation, call: 1 } });
        hostile.tree.create("p"); // negative control: still works
      });
    }
  });
});

describe("CWE-1321: form fields, names, keys, types and tags", () => {
  for (const key of KEYS) {
    it(`${key} as a form field is refused, and writes nothing`, () => {
      untouched(() => {
        const { port } = world();
        const input = port.tree.create("input");
        assert.throws(() => port.forms.write(input, key, hostileValue), DomInputError);
        assert.throws(() => port.forms.read(input, key), DomInputError);
        port.forms.write(input, "checked", true); // negative control
        port.forms.write(input, "scrollTop", 3);
        assert.equal(port.forms.read(input, "checked"), true);
        assert.equal(port.forms.read(input, "scrollTop"), 3);
      });
    });

    it(`${key} as a name, key, type, tag or selector stays ordinary data or is refused`, () => {
      untouched(() => {
        const { port, control } = world();
        const root = port.tree.documentRoot();
        const p = port.tree.create("p");
        port.tree.append(root, p);
        const refusedOr = (work) => {
          try {
            work();
          } catch (error) {
            assert.ok(error instanceof DomInputError || error instanceof DomHandleError, String(error));
          }
        };
        refusedOr(() => port.attributes.set(p, key, "v"));
        refusedOr(() => port.attributes.get(p, key));
        refusedOr(() => port.attributes.data(p, key));
        refusedOr(() => port.attributes.remove(p, key));
        refusedOr(() => port.events.listen(root, key, () => {})());
        refusedOr(() => port.events.dispatch(root, own(key, hostileValue, { type: "go" })));
        refusedOr(() => port.tree.create(key));
        refusedOr(() => port.components.define(key, {}));
        refusedOr(() => port.components.define(`x-${key.toLowerCase()}`, own(key, hostileValue)));
        refusedOr(() => port.tree.queryAll(root, `[${key}]`));
        refusedOr(() => control.listenerTypes(key));
      });
    });
  }

  it("negative control: the check does notice a write to what it watches", () => {
    // A stand-in for a shared prototype: the real ones are never written to.
    const watched = Object.create(null);
    assert.throws(() =>
      untouched(() => {
        Object.defineProperty(watched, "polluted", { value: 1, configurable: true });
      }, [watched]),
    );
  });
});
