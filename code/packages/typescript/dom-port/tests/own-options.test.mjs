// CWE-1321: an option the caller did not give is absent, whatever a polluted
// prototype says. Read through the chain, pollution turned off the log cap,
// sent events out of a shadow root and started the geometry lie.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomInputError, createDomBudget, createHostileDom, createRecordingDom } from "../dist/index.js";
import { pollutedRealm } from "./polluted-realm.mjs";

const budget = createDomBudget();
const lie = { x: 1, y: 2, width: 3, height: 4 };

const realm = pollutedRealm({
  maxLog: Number.MAX_SAFE_INTEGER,
  composed: true,
  bubbles: true,
  key: "Enter",
  ctrlKey: true,
  metaKey: true,
  shiftKey: true,
  altKey: true,
  isComposing: true,
  button: 2,
  pointerId: 3,
  clientX: 4,
  clientY: 5,
  detail: "planted",
  lieAboutGeometry: lie,
  throwOn: { operation: "geometry.rect", call: 1 },
  rewriteText: () => "planted",
});

describe("CWE-1321: caller options are read only where the caller wrote them", () => {
  it("negative control: the realm really is polluted, and only that realm", () => {
    assert.equal(realm.plain().bubbles, true);
    assert.equal({}.bubbles, undefined);
  });

  it("maxLog keeps its default", () => {
    const { port, control } = createRecordingDom(realm.plain({ budget }));
    for (let i = 0; i < 10_005; i++) port.focus.active();
    assert.equal(control.calls.length, 10_000);
    assert.equal(control.droppedCalls, 5);
  });

  it("an event init that says only its type does not bubble or cross a shadow root", () => {
    const { port } = createRecordingDom({ budget });
    const host = port.tree.create("div");
    port.tree.append(port.tree.documentRoot(), host);
    const inner = port.tree.create("span");
    port.tree.append(port.components.attachShadow(host), inner);
    const heard = [];
    let seen;
    port.events.listen(port.tree.documentRoot(), "secret", () => heard.push("outside"));
    port.events.listen(inner, "secret", (event) => (seen = event));
    port.events.dispatch(inner, realm.plain({ type: "secret" }));
    assert.deepEqual(heard, []);
    assert.deepEqual(
      [seen.bubbles, seen.composed, seen.key, seen.ctrlKey, seen.metaKey, seen.shiftKey, seen.altKey],
      [false, false, "", false, false, false, false],
    );
    assert.deepEqual(
      [seen.isComposing, seen.button, seen.pointerId, seen.clientX, seen.clientY, seen.detail],
      [false, 0, 0, 0, 0, null],
    );
  });

  it("an empty fault plan injects nothing", () => {
    const { port } = createRecordingDom({ budget });
    const hostile = createHostileDom(port, realm.plain());
    const node = hostile.tree.create("div");
    hostile.tree.setText(node, "true text");
    assert.equal(hostile.geometry.rect(node).width, 0);
    assert.equal(hostile.tree.text(node), "true text");
  });

  it("negative control: options the caller does give are used, whatever their realm", () => {
    const { port, control } = createRecordingDom(realm.plain({ budget, maxLog: 1 }));
    port.focus.active();
    port.focus.active();
    assert.equal(control.calls.length, 1);
    const hostile = createHostileDom(port, realm.plain({ lieAboutGeometry: realm.plain(lie) }));
    assert.deepEqual({ ...hostile.geometry.rect(port.tree.documentRoot()) }, lie);
  });
});

describe("CWE-1321: a required field cannot be supplied by a prototype either", () => {
  const needed = pollutedRealm({ budget, type: "go", operation: "tree.create", call: 1, ...lie });
  const world = () => createRecordingDom({ budget });

  it("the budget", () => {
    assert.throws(() => createRecordingDom(needed.plain()), DomInputError);
  });

  it("an event type", () => {
    const { port } = world();
    assert.throws(() => port.events.dispatch("host", needed.plain()), { code: "not-a-string" });
  });

  /** `whole` without one field, in the polluted realm: that field is inherited. */
  const without = (whole, field) => {
    const { [field]: _, ...rest } = whole;
    return needed.plain(rest);
  };

  it("each of a fault's operation and call", () => {
    const { port } = world();
    for (const field of ["operation", "call"]) {
      const throwOn = without({ operation: "tree.create", call: 1 }, field);
      assert.throws(() => createHostileDom(port, { throwOn }), { code: "fault-plan" }, field);
    }
  });

  it("each side of a lie and of a scripted rectangle", () => {
    const { port, control } = world();
    for (const side of Object.keys(lie)) {
      const rect = without(lie, side);
      assert.throws(() => createHostileDom(port, { lieAboutGeometry: rect }), { code: "fault-plan" }, side);
      assert.throws(() => control.setRect(port.tree.documentRoot(), rect), { code: "rect" }, side);
    }
  });
});
