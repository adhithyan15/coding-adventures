// Custom elements without HTMLElement, scripted geometry, and focus.
import { sameNodes } from "./same-nodes.mjs";
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomBudgetError, DomInputError, createDomBudget, createRecordingDom } from "../dist/index.js";

const fresh = (overrides = {}) => createRecordingDom({ budget: createDomBudget(overrides) });

describe("components", () => {
  it("runs connected when a defined element enters the document, once per element", () => {
    const { port } = fresh();
    const seen = [];
    port.components.define("x-card", { connected: (host) => seen.push(host) });
    const outer = port.tree.create("x-card");
    const inner = port.tree.create("x-card");
    port.tree.append(outer, inner);
    assert.deepEqual(seen, [], "not connected while detached");
    port.tree.append(port.tree.documentRoot(), outer);
    sameNodes(seen, [outer, inner]);
  });

  it("upgrades elements already in the document when defined", () => {
    const { port } = fresh();
    const outer = port.tree.create("x-late");
    const inner = port.tree.create("x-late");
    port.tree.append(outer, inner);
    port.tree.append(port.tree.documentRoot(), outer);
    const seen = [];
    port.components.define("x-late", { connected: (host) => seen.push(host) });
    sameNodes(seen, [outer, inner], "each element exactly once");
  });

  it("connects elements inserted by replaceChildren", () => {
    const { port } = fresh();
    const seen = [];
    port.components.define("x-row", { connected: (host) => seen.push(host) });
    const row = port.tree.create("x-row");
    port.tree.replaceChildren(port.tree.documentRoot(), [row]);
    sameNodes(seen, [row]);
  });

  it("reports observed attribute changes only, for connected elements", () => {
    const { port } = fresh();
    const changes = [];
    port.components.define("x-pill", {
      observedAttributes: ["label"],
      attributeChanged: (host, name, oldValue, newValue) => changes.push([name, oldValue, newValue]),
    });
    const pill = port.tree.create("x-pill");
    port.attributes.set(pill, "label", "detached");
    port.tree.append(port.tree.documentRoot(), pill);
    port.attributes.set(pill, "label", "a");
    port.attributes.set(pill, "title", "ignored");
    port.attributes.remove(pill, "label");
    port.forms.write(pill, "disabled", true);
    assert.deepEqual(changes, [
      ["label", "detached", "a"],
      ["label", "a", null],
    ]);
  });

  it("records a throwing lifecycle callback instead of breaking the insert", () => {
    const { port, control } = fresh();
    port.components.define("x-bad", {
      connected: () => {
        throw new Error("lifecycle");
      },
    });
    const bad = port.tree.create("x-bad");
    port.tree.append(port.tree.documentRoot(), bad);
    assert.equal(port.tree.parent(bad), port.tree.documentRoot());
    assert.equal(control.errors[0].message, "lifecycle");
  });

  it("refuses bad tags, redefinition and bad lifecycles (CWE-20)", () => {
    const { port } = fresh();
    for (const tag of ["card", "X-card", "x-", "", 5]) {
      assert.throws(() => port.components.define(tag, {}), DomInputError, String(tag));
    }
    port.components.define("x-once", {});
    assert.throws(() => port.components.define("x-once", {}), (e) => e.code === "already-defined");
    assert.throws(() => port.components.define("x-null", null), (e) => e.code === "lifecycle");
  });

  it("copies the lifecycle, so later mutation by the caller has no effect", () => {
    const { port } = fresh();
    const seen = [];
    const lifecycle = { connected: () => seen.push("original") };
    port.components.define("x-copy", lifecycle);
    lifecycle.connected = () => seen.push("swapped");
    port.tree.append(port.tree.documentRoot(), port.tree.create("x-copy"));
    assert.deepEqual(seen, ["original"]);
  });

  it("attaches one open shadow root per host, outside document queries", () => {
    const { port, control } = fresh();
    const host = port.tree.create("x-shell");
    assert.equal(port.components.shadowRoot(host), null);
    const shadow = port.components.attachShadow(host);
    assert.equal(port.components.shadowRoot(host), shadow);
    assert.throws(() => port.components.attachShadow(host), (e) => e.code === "shadow-exists");
    const button = port.tree.create("button");
    port.tree.append(shadow, button);
    port.tree.append(port.tree.documentRoot(), host);
    assert.equal(port.tree.query(port.tree.documentRoot(), "button"), null, "encapsulated");
    assert.equal(port.tree.query(shadow, "button"), button);
    assert.equal(port.tree.localName(shadow), null);
    assert.match(control.outline(), /<x-shell>\n {4}<#shadow-root>\n {6}<button>/);
    // Removing the host retires its shadow tree too.
    const live = control.liveNodes();
    port.tree.remove(host);
    assert.equal(control.liveNodes(), live - 3);
    assert.throws(() => port.tree.children(shadow), (e) => e.problem === "retired");
  });

  it("a shadow root counts as a level of depth", () => {
    const { port } = fresh({ maxDepth: 3 });
    const outer = port.tree.create("div");
    const host = port.tree.create("x-host");
    port.tree.append(outer, host);
    const shadow = port.components.attachShadow(host); // outer 1, host 2, shadow 3
    assert.throws(() => port.tree.append(shadow, port.tree.create("b")), DomBudgetError);
    assert.throws(() => port.tree.setText(shadow, "x"), DomBudgetError);
    // Negative control: one level shallower, a shadow root still has room.
    const room = port.tree.create("x-room");
    const roomShadow = port.components.attachShadow(room); // room 1, shadow 2
    port.tree.append(roomShadow, port.tree.create("b"));
    assert.throws(() => attachTooDeep(port), DomBudgetError);
  });
});

/** A host at depth 3 under maxDepth 3 has no room for a shadow root. */
function attachTooDeep(port) {
  const a = port.tree.create("div");
  const b = port.tree.create("div");
  const host = port.tree.create("x-full");
  port.tree.append(a, b);
  port.tree.append(b, host);
  return port.components.attachShadow(host);
}

describe("geometry", () => {
  it("returns scripted rectangles, and the topmost element under a point", () => {
    const { port, control } = fresh();
    const back = port.tree.create("div");
    const front = port.tree.create("div");
    port.tree.append(port.tree.documentRoot(), back);
    port.tree.append(port.tree.documentRoot(), front);
    control.setRect(back, { x: 0, y: 0, width: 100, height: 100 });
    control.setRect(front, { x: 50, y: 50, width: 10, height: 10 });
    assert.equal(port.geometry.elementAt(5, 5), back);
    assert.equal(port.geometry.elementAt(55, 55), front, "later in document order is on top");
    assert.equal(port.geometry.elementAt(60, 60), back, "right and bottom edges are exclusive");
    assert.equal(port.geometry.elementAt(500, 5), null);
    assert.deepEqual({ ...port.geometry.rect(front) }, { x: 50, y: 50, width: 10, height: 10 });
    assert.deepEqual({ ...port.geometry.rect(port.tree.create("p")) }, { x: 0, y: 0, width: 0, height: 0 });
  });

  it("answers null for non-finite points (CWE-20, CWE-369)", () => {
    const { port, control } = fresh();
    const div = port.tree.create("div");
    port.tree.append(port.tree.documentRoot(), div);
    control.setRect(div, { x: 0, y: 0, width: 10, height: 10 });
    for (const [x, y] of [[Number.NaN, 1], [1, Infinity], [-Infinity, 0]]) {
      assert.equal(port.geometry.elementAt(x, y), null);
    }
  });

  it("records pointer captures and refuses bad pointer ids", () => {
    const { port, control } = fresh();
    const div = port.tree.create("div");
    port.geometry.capturePointer(div, 7);
    assert.deepEqual(control.captures.map((c) => [c.node === div, c.pointerId]), [[true, 7]]);
    assert.throws(() => port.geometry.capturePointer(div, 1.5), DomInputError);
  });
});

describe("focus", () => {
  it("focuses connected elements only, and forgets retired ones", () => {
    const { port } = fresh();
    const input = port.tree.create("input");
    assert.equal(port.focus.active(), null);
    port.focus.focus(input);
    assert.equal(port.focus.active(), null, "a detached element cannot take focus");
    port.tree.append(port.tree.documentRoot(), input);
    port.focus.focus(input);
    assert.equal(port.focus.active(), input);
    port.tree.remove(input);
    assert.equal(port.focus.active(), null);
  });
});
