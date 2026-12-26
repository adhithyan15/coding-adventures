// Events: listening, dispatch paths, the host target, user simulation, and
// the hostile shapes (re-entrancy, storms, throwing listeners).
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomBudgetError, DomInputError, createDomBudget, createRecordingDom } from "../dist/index.js";

const fresh = (overrides = {}) => createRecordingDom({ budget: createDomBudget(overrides) });

function nested(port) {
  const outer = port.tree.create("div");
  const inner = port.tree.create("button");
  port.tree.append(outer, inner);
  port.tree.append(port.tree.documentRoot(), outer);
  return { outer, inner };
}

describe("dispatch", () => {
  it("does not bubble unless asked, like the DOM", () => {
    const { port } = fresh();
    const { outer, inner } = nested(port);
    const heard = [];
    port.events.listen(outer, "ping", (e) => heard.push(["outer", e.target === inner, e.currentTarget === outer]));
    port.events.listen(inner, "ping", (e) => heard.push(["inner", e.target === inner, e.currentTarget === inner]));
    port.events.dispatch(inner, { type: "ping" });
    assert.deepEqual(heard, [["inner", true, true]]);
    port.events.dispatch(inner, { type: "ping", bubbles: true });
    assert.deepEqual(heard.slice(1), [["inner", true, true], ["outer", true, true]]);
  });

  it("delivers a frozen, null-prototype event with defaults filled in", () => {
    const { port } = fresh();
    const { inner } = nested(port);
    let seen;
    port.events.listen(inner, "keydown", (e) => (seen = e));
    port.events.dispatch(inner, { type: "keydown", key: "Enter", ctrlKey: true, detail: { a: 1 } });
    assert.ok(Object.isFrozen(seen));
    assert.equal(Object.getPrototypeOf(seen), null);
    assert.equal(seen.key, "Enter");
    assert.equal(seen.ctrlKey, true);
    assert.equal(seen.metaKey, false);
    assert.equal(seen.isComposing, false);
    assert.equal(seen.clientX, 0);
    assert.deepEqual(seen.detail, { a: 1 });
    assert.throws(() => {
      seen.key = "Escape";
    }, TypeError);
  });

  it("reports preventDefault", () => {
    const { port } = fresh();
    const { outer, inner } = nested(port);
    assert.equal(port.events.dispatch(inner, { type: "click", bubbles: true }).defaultPrevented, false);
    port.events.listen(outer, "click", (e) => e.preventDefault());
    assert.equal(port.events.dispatch(inner, { type: "click", bubbles: true }).defaultPrevented, true);
  });

  it("fixes the path before listeners run", () => {
    const { port } = fresh();
    const { outer, inner } = nested(port);
    const heard = [];
    port.events.listen(inner, "go", () => {
      heard.push("inner");
      port.tree.remove(inner);
    });
    port.events.listen(outer, "go", () => heard.push("outer"));
    port.events.dispatch(inner, { type: "go", bubbles: true });
    assert.deepEqual(heard, ["inner", "outer"]);
  });

  it("a listener added during dispatch waits for the next dispatch (CWE-835)", () => {
    // Without a snapshot of the listener list, a listener that adds a
    // listener would keep the loop growing for as long as it ran.
    const { port } = fresh();
    const { inner } = nested(port);
    const heard = [];
    port.events.listen(inner, "go", () => {
      heard.push("first");
      if (heard.length === 1) port.events.listen(inner, "go", () => heard.push("added"));
    });
    port.events.dispatch(inner, { type: "go" });
    assert.deepEqual(heard, ["first"]);
    port.events.dispatch(inner, { type: "go" });
    assert.deepEqual(heard, ["first", "first", "added"]);
  });

  it("host events reach host listeners only", () => {
    const { port } = fresh();
    const { inner } = nested(port);
    const heard = [];
    port.events.listen("host", "mosaic-host-ready", (e) => heard.push(e.target));
    port.events.listen(inner, "mosaic-host-ready", () => heard.push("node"));
    port.events.dispatch("host", { type: "mosaic-host-ready" });
    assert.deepEqual(heard, [null]);
  });

  it("listen returns an idempotent disposer", () => {
    const { port } = fresh();
    const { inner } = nested(port);
    let count = 0;
    const listener = () => count++;
    const off = port.events.listen(inner, "x", listener);
    port.events.listen(inner, "x", listener);
    port.events.dispatch(inner, { type: "x" });
    off();
    off();
    port.events.dispatch(inner, { type: "x" });
    assert.equal(count, 3);
  });

  it("refuses bad types, listeners and init records (CWE-20)", () => {
    const { port } = fresh();
    const { inner } = nested(port);
    for (const type of ["", "1x", "a b", "on:click", 7]) {
      assert.throws(() => port.events.listen(inner, type, () => {}), DomInputError, String(type));
      assert.throws(() => port.events.dispatch(inner, { type }), DomInputError, String(type));
    }
    assert.throws(() => port.events.listen(inner, "x", "alert(1)"), DomInputError);
    assert.throws(() => port.events.dispatch(inner, null), DomInputError);
  });
});

describe("shadow roots", () => {
  it("a bubbling event stops at the shadow root unless composed", () => {
    const { port } = fresh();
    const host = port.tree.create("x-card");
    port.tree.append(port.tree.documentRoot(), host);
    const shadow = port.components.attachShadow(host);
    const button = port.tree.create("button");
    port.tree.append(shadow, button);
    const heard = [];
    port.events.listen(shadow, "click", () => heard.push("shadow"));
    port.events.listen(host, "click", () => heard.push("host"));
    port.events.dispatch(button, { type: "click", bubbles: true });
    assert.deepEqual(heard, ["shadow"]);
    port.events.dispatch(button, { type: "click", bubbles: true, composed: true });
    assert.deepEqual(heard, ["shadow", "shadow", "host"]);
  });
});

describe("user simulation", () => {
  it("click on a disabled control dispatches nothing, as in a browser", () => {
    const { port, control } = fresh();
    const { outer, inner } = nested(port);
    const heard = [];
    port.events.listen(outer, "click", () => heard.push("click"));
    port.attributes.set(inner, "disabled", "");
    assert.equal(control.click(inner).dispatched, false);
    assert.deepEqual(heard, []);
    port.attributes.remove(inner, "disabled");
    assert.equal(control.click(inner).dispatched, true);
    assert.deepEqual(heard, ["click"]);
    // A disabled attribute on a non-control element does not block clicks.
    port.attributes.set(outer, "disabled", "");
    assert.equal(control.click(outer).dispatched, true);
  });

  it("type sets the value and dispatches a bubbling input", () => {
    const { port, control } = fresh();
    const input = port.tree.create("input");
    port.tree.append(port.tree.documentRoot(), input);
    const seen = [];
    port.events.listen(port.tree.documentRoot(), "input", (e) => seen.push(port.forms.read(e.target, "value")));
    control.type(input, "venture");
    assert.deepEqual(seen, ["venture"]);
  });
});

describe("hostile event shapes", () => {
  it("re-entrant dispatch is bounded by maxDispatchDepth (CWE-674, CWE-835)", () => {
    const { port, control } = fresh({ maxDispatchDepth: 4 });
    const { inner } = nested(port);
    let depth = 0;
    port.events.listen(inner, "again", () => {
      depth += 1;
      port.events.dispatch(inner, { type: "again" });
    });
    port.events.dispatch(inner, { type: "again" });
    assert.equal(depth, 4, "exactly maxDispatchDepth levels ran");
    assert.equal(control.errors.length, 1);
    assert.ok(control.errors[0] instanceof DomBudgetError);
    assert.equal(control.errors[0].limit, "maxDispatchDepth");
    // The counter unwound: a fresh dispatch works again.
    depth = 0;
    port.events.dispatch(inner, { type: "again" });
    assert.equal(depth, 4);
  });

  it("a throwing listener is recorded and the others still run", () => {
    const { port, control } = fresh();
    const { outer, inner } = nested(port);
    const heard = [];
    port.events.listen(inner, "x", () => {
      throw new Error("boom");
    });
    port.events.listen(inner, "x", () => heard.push("second"));
    port.events.listen(outer, "x", () => heard.push("outer"));
    port.events.dispatch(inner, { type: "x", bubbles: true });
    assert.deepEqual(heard, ["second", "outer"]);
    assert.equal(control.errors.length, 1);
    assert.equal(control.errors[0].message, "boom");
  });

  it("listeners per target are capped (CWE-770, CWE-1050)", () => {
    const { port } = fresh({ maxListenersPerTarget: 3 });
    const { inner } = nested(port);
    port.events.listen(inner, "a", () => {});
    port.events.listen(inner, "b", () => {});
    const off = port.events.listen(inner, "c", () => {});
    assert.throws(() => port.events.listen(inner, "d", () => {}), (e) => e instanceof DomBudgetError);
    off();
    port.events.listen(inner, "d", () => {});
    for (let i = 0; i < 3; i++) port.events.listen("host", `h${i}`, () => {});
    assert.throws(() => port.events.listen("host", "h9", () => {}), DomBudgetError);
  });

  it("an event storm completes and every event is delivered (CWE-400)", () => {
    const { port } = fresh();
    const { inner } = nested(port);
    let count = 0;
    port.events.listen(inner, "pointermove", () => count++);
    for (let i = 0; i < 50_000; i++) port.events.dispatch(inner, { type: "pointermove", clientX: i });
    assert.equal(count, 50_000);
  });

  it("events for retired nodes are refused, not delivered", () => {
    const { port } = fresh();
    const { inner } = nested(port);
    port.tree.remove(inner);
    assert.throws(() => port.events.dispatch(inner, { type: "click" }), (e) => e.problem === "retired");
  });
});
