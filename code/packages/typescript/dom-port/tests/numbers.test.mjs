// CWE-20: every numeric argument position has a rule for -0, NaN and the
// infinities. Nothing non-finite is ever stored, and -0 is stored as +0 (what
// an `unsigned long` in the DOM would give).
//
// | position | accepts | -0 |
// |---|---|---|
// | scrollTop, selectionStart, selectionEnd | safe integer >= 0 | 0 |
// | pointerId (capture and event), button | safe integer | 0 |
// | clientX, clientY (event) | finite number | 0 |
// | setRect x, y | finite number | 0 |
// | setRect width, height | finite number >= 0 | 0 |
// | elementAt x, y | any number; non-finite finds nothing | same as 0 |
// | maxLog | safe integer >= 0 | 0 |
// | budget limits | safe integer >= 1 | refused |
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomInputError, createDomBudget, createRecordingDom } from "../dist/index.js";

const NOT_FINITE = [Number.NaN, Infinity, -Infinity];
const UNSAFE = [1.5, 2 ** 53];

function world() {
  const { port, control } = createRecordingDom({ budget: createDomBudget() });
  const node = port.tree.create("textarea");
  port.tree.append(port.tree.documentRoot(), node);
  return { port, control, node };
}

/** Send one event with `field` set and report what the listener saw. */
function event(w, field, value) {
  let seen;
  const stop = w.port.events.listen(w.node, "go", (e) => (seen = e[field]));
  try {
    w.port.events.dispatch(w.node, { type: "go", [field]: value });
  } finally {
    stop();
  }
  return seen;
}

const rectWith = (field) => (w, value) => {
  w.control.setRect(w.node, { x: 1, y: 1, width: 1, height: 1, [field]: value });
  return w.port.geometry.rect(w.node)[field];
};

const formField = (field) => (w, value) => {
  w.port.forms.write(w.node, field, value);
  return w.port.forms.read(w.node, field);
};

/** name, put-and-read-back, values it refuses, values it keeps. */
const POSITIONS = [
  ...["scrollTop", "selectionStart", "selectionEnd"].map((field) => [
    field,
    formField(field),
    [...NOT_FINITE, ...UNSAFE, -1],
    [0, 7],
  ]),
  [
    "capturePointer pointerId",
    (w, value) => {
      w.port.geometry.capturePointer(w.node, value);
      return w.control.captures.at(-1).pointerId;
    },
    [...NOT_FINITE, ...UNSAFE],
    [0, 7, -1],
  ],
  ...["button", "pointerId"].map((field) => [
    `event ${field}`,
    (w, value) => event(w, field, value),
    [...NOT_FINITE, ...UNSAFE],
    [0, 2, -1],
  ]),
  ...["clientX", "clientY"].map((field) => [
    `event ${field}`,
    (w, value) => event(w, field, value),
    NOT_FINITE,
    [0, -2.5, 1e9],
  ]),
  ...["x", "y"].map((field) => [`setRect ${field}`, rectWith(field), [...NOT_FINITE, "1", undefined], [0, -2.5]]),
  ...["width", "height"].map((field) => [
    `setRect ${field}`,
    rectWith(field),
    [...NOT_FINITE, -1, "1", undefined],
    [0, 2.5],
  ]),
];

describe("CWE-20: numeric positions", () => {
  for (const [name, put, refused, kept] of POSITIONS) {
    it(`${name}: refuses ${refused.map(String).join(", ")}`, () => {
      const w = world();
      put(w, 0);
      const before = w.control.captures.length;
      for (const value of refused) {
        assert.throws(() => put(w, value), DomInputError, `${name} ${String(value)}`);
      }
      assert.equal(w.control.captures.length, before);
    });

    it(`${name}: stores -0 as 0, and keeps legal values (negative control)`, () => {
      const w = world();
      assert.ok(Object.is(put(w, -0), 0), "-0 became +0");
      for (const value of kept) assert.equal(put(w, value), value);
    });
  }

  it("setRect: a refused rectangle leaves the old one", () => {
    const w = world();
    w.control.setRect(w.node, { x: 1, y: 2, width: 3, height: 4 });
    assert.throws(() => w.control.setRect(w.node, { x: 9, y: 9, width: 9, height: Number.NaN }), DomInputError);
    assert.deepEqual({ ...w.port.geometry.rect(w.node) }, { x: 1, y: 2, width: 3, height: 4 });
    for (const rect of [null, undefined, 5, [1, 2, 3, 4]]) {
      assert.throws(() => w.control.setRect(w.node, rect), DomInputError);
    }
  });

  it("elementAt finds nothing at a non-finite point, and treats -0 as 0", () => {
    const w = world();
    w.control.setRect(w.node, { x: 0, y: 0, width: 5, height: 5 });
    for (const value of NOT_FINITE) {
      assert.equal(w.port.geometry.elementAt(value, 1), null);
      assert.equal(w.port.geometry.elementAt(1, value), null);
    }
    assert.equal(w.port.geometry.elementAt(-0, -0), w.node);
  });

  it("maxLog -0 is 0, and a budget limit of -0 is refused", () => {
    const { port, control } = createRecordingDom({ budget: createDomBudget(), maxLog: -0 });
    port.tree.documentRoot();
    assert.equal(control.calls.length, 0);
    assert.equal(control.droppedCalls, 1);
    assert.throws(() => createDomBudget({ maxDepth: -0 }), DomInputError);
  });
});
