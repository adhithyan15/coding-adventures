// CWE-20 / CWE-843: TypeScript types are gone at run time. Every argument
// position that takes a caller's value is given every wrong kind of value, and
// must answer with one of the port's typed errors, never a TypeError from
// somewhere inside, and never by carrying on.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DomBudgetError,
  DomHandleError,
  DomInputError,
  DEFAULT_DOM_BUDGET,
  SUB_PORTS,
  attenuateBudget,
  createDomBudget,
  createHostileDom,
  createRecordingDom,
  isScriptUrl,
  utf8LengthUpTo,
} from "../dist/index.js";

const SAMPLES = {
  undefined: undefined,
  null: null,
  boolean: true,
  number: 7,
  nan: Number.NaN,
  bigint: 1n,
  symbol: Symbol("s"),
  string: "zz zz",
  array: [],
  object: {},
  function: () => {},
};

/** Every sample except the kinds a position legitimately takes. */
const except = (...kinds) => Object.keys(SAMPLES).filter((kind) => !kinds.includes(kind));

function world() {
  const { port, control } = createRecordingDom({ budget: createDomBudget() });
  const div = port.tree.create("div");
  port.tree.append(port.tree.documentRoot(), div);
  const input = port.tree.create("input");
  return { port, control, div, input };
}

const typed = (error) =>
  error instanceof DomInputError || error instanceof DomHandleError || error instanceof DomBudgetError;

/**
 * One row per operation: a valid argument list, and for each position the
 * kinds that must be refused.
 */
const node = except();
const name = except("string");
const object = except("object");
const PORT = {
  "tree.documentRoot": [() => [], []],
  "tree.create": [() => ["p"], [name]],
  "tree.append": [(w) => [w.div, w.input], [node, node]],
  "tree.remove": [(w) => [w.div], [node]],
  "tree.replaceChildren": [(w) => [w.div, [w.input]], [node, except("array")]],
  "tree.setText": [(w) => [w.div, "t"], [node, name]],
  "tree.text": [(w) => [w.div], [node]],
  "tree.localName": [(w) => [w.div], [node]],
  "tree.parent": [(w) => [w.div], [node]],
  "tree.children": [(w) => [w.div], [node]],
  "tree.contains": [(w) => [w.div, w.div], [node, node]],
  "tree.query": [(w) => [w.div, "p"], [node, name]],
  "tree.queryAll": [(w) => [w.div, "p"], [node, name]],
  "tree.closest": [(w) => [w.div, "p"], [node, name]],
  "tree.byTagName": [(w) => [w.div, "p"], [node, name]],
  "attributes.get": [(w) => [w.div, "a"], [node, name]],
  "attributes.set": [(w) => [w.div, "a", "v"], [node, name, name]],
  "attributes.remove": [(w) => [w.div, "a"], [node, name]],
  "attributes.has": [(w) => [w.div, "a"], [node, name]],
  "attributes.data": [(w) => [w.div, "a"], [node, name]],
  "attributes.setStyleText": [(w) => [w.div, "x"], [node, name]],
  "forms.read": [(w) => [w.input, "value"], [node, except()]],
  "forms.write": [(w) => [w.input, "value", "v"], [node, except(), name]],
  "focus.focus": [(w) => [w.div], [node]],
  "focus.active": [() => [], []],
  "events.listen": [(w) => [w.div, "go", () => {}], [node, name, except("function")]],
  "events.dispatch": [(w) => [w.div, { type: "go" }], [node, except()]],
  "geometry.elementAt": [() => [1, 1], [except("number", "nan"), except("number", "nan")]],
  "geometry.rect": [(w) => [w.div], [node]],
  "geometry.capturePointer": [(w) => [w.div, 1], [node, except("number")]],
  "components.define": [() => ["x-a", {}], [name, object]],
  "components.attachShadow": [(w) => [w.div], [node]],
  "components.shadowRoot": [(w) => [w.div], [node]],
};

function check(label, call, valid, positions, make) {
  it(`${label}: refuses every wrong type, and accepts a valid call`, () => {
    positions.forEach((kinds, position) => {
      for (const kind of kinds) {
        const w = make();
        const args = valid(w);
        args[position] = SAMPLES[kind];
        assert.throws(
          () => call(w, args),
          (error) => typed(error) || assert.fail(`argument ${position} = ${kind}: ${error}`),
          `argument ${position} = ${kind} was accepted`,
        );
      }
    });
    const w = make();
    call(w, valid(w)); // negative control
  });
}

describe("CWE-20: every port operation checks its argument types", () => {
  it("the table covers every method of the port", () => {
    const { port } = world();
    const methods = SUB_PORTS.flatMap((sub) => Object.keys(port[sub]).map((method) => `${sub}.${method}`));
    assert.deepEqual(Object.keys(PORT).sort(), methods.sort());
  });

  for (const [operation, [valid, positions]] of Object.entries(PORT)) {
    const [sub, method] = operation.split(".");
    check(operation, (w, args) => w.port[sub][method](...args), valid, positions, world);
  }
});

const budget = () => createDomBudget();
const none = () => ({});
const API = {
  "createRecordingDom(options)": [createRecordingDom, () => [{ budget: budget() }], [except()]],
  "createRecordingDom maxLog": [(maxLog) => createRecordingDom({ budget: budget(), maxLog }), () => [1], [except("number", "undefined")]],
  "createDomBudget(overrides)": [createDomBudget, () => [{}], [except("object", "undefined")]],
  "attenuateBudget(base, lower)": [attenuateBudget, () => [DEFAULT_DOM_BUDGET, {}], [except(), except("object")]],
  "utf8LengthUpTo(text, limit)": [utf8LengthUpTo, () => ["a", 4], [name, except("number")]],
  "isScriptUrl(value)": [isScriptUrl, () => ["a"], [name]],
  "createHostileDom(inner, plan)": [createHostileDom, () => [world().port, {}], [except(), except("object")]],
  "plan.throwOn": [
    (throwOn) => createHostileDom(world().port, { throwOn }),
    () => [{ operation: "tree.append", call: 1 }],
    [except("undefined")],
  ],
  "plan.throwOn.operation": [
    (operation) => createHostileDom(world().port, { throwOn: { operation, call: 1 } }),
    () => ["tree.append"],
    [name],
  ],
  "plan.rewriteText": [
    (rewriteText) => createHostileDom(world().port, { rewriteText }),
    () => [(_op, value) => value],
    [except("function", "undefined")],
  ],
  "plan.lieAboutGeometry": [
    (lieAboutGeometry) => createHostileDom(world().port, { lieAboutGeometry }),
    () => [{ x: Number.NaN, y: 0, width: -1, height: Infinity }],
    [except("undefined")],
  ],
};

const CONTROL = {
  "control.setRect": [(w) => [w.div, { x: 0, y: 0, width: 1, height: 1 }], [node, except()]],
  "control.click": [(w) => [w.div], [node]],
  "control.type": [(w) => [w.input, "v"], [node, name]],
  "control.outline": [(w) => [w.div], [except("undefined")]],
  "control.listenerTypes": [(w) => [w.div], [node]],
};

describe("CWE-20: the other entry points check theirs", () => {
  for (const [label, [call, valid, positions]] of Object.entries(API)) {
    check(label, (_w, args) => call(...args), valid, positions, none);
  }

  it("the table covers every method of the control", () => {
    const { control } = world();
    const methods = Object.keys(control).filter((key) => typeof Object.getOwnPropertyDescriptor(control, key).value === "function");
    const noArguments = ["liveNodes", "childListWork", "measuredChars", "ancestorSteps", "subtreeVisits"];
    const withArguments = methods.filter((m) => !noArguments.includes(m)).map((m) => `control.${m}`);
    assert.deepEqual(Object.keys(CONTROL).sort(), withArguments.sort());
  });

  for (const [label, [valid, positions]] of Object.entries(CONTROL)) {
    check(label, (w, args) => w.control[label.split(".")[1]](...args), valid, positions, world);
  }

  it("an inner port with a part missing is refused, not crashed on", () => {
    const { port } = world();
    for (const sub of SUB_PORTS) {
      assert.throws(() => createHostileDom({ ...port, [sub]: null }, {}), DomInputError);
      assert.throws(() => createHostileDom({ ...port, [sub]: {} }, {}), DomInputError);
    }
  });

  it("a rewriteText that returns a non-string is refused at the read", () => {
    const { port, div } = world();
    const hostile = createHostileDom(port, { rewriteText: () => 5 });
    assert.throws(() => hostile.tree.text(div), DomInputError);
  });

  it("a component callback that is not a function is refused at define", () => {
    const { port } = world();
    for (const lifecycle of [[], { connected: 5 }, { attributeChanged: "x" }]) {
      assert.throws(() => port.components.define("x-a", lifecycle), DomInputError);
    }
  });

  it("forms.read refuses a name that is not a field", () => {
    const { port, input } = world();
    for (const field of ["", "Value", "toString", "constructor", "__proto__"]) {
      assert.throws(() => port.forms.read(input, field), DomInputError, field);
    }
  });
});
