// Attributes, the dataset read, inline style, and form-control state.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import {
  DomBudgetError,
  DomInputError,
  URL_ATTRIBUTES,
  createDomBudget,
  createRecordingDom,
  isScriptUrl,
} from "../dist/index.js";

const fresh = (overrides = {}) => createRecordingDom({ budget: createDomBudget(overrides) });
const isInput = (code) => (error) => error instanceof DomInputError && error.code === code;

describe("attributes", () => {
  it("get, set, has, remove", () => {
    const { port } = fresh();
    const { attributes, tree } = port;
    const a = tree.create("a");
    assert.equal(attributes.get(a, "title"), null);
    assert.equal(attributes.has(a, "title"), false);
    attributes.set(a, "title", "x");
    attributes.set(a, "title", "y");
    assert.equal(attributes.get(a, "title"), "y");
    assert.equal(attributes.has(a, "title"), true);
    attributes.remove(a, "title");
    attributes.remove(a, "title");
    assert.equal(attributes.get(a, "title"), null);
  });

  it("stores hostile values verbatim (CWE-79/116 are the serializer's job)", () => {
    const { port } = fresh();
    const a = port.tree.create("a");
    for (const value of ['"><script>alert(1)</script>', "{{{x}}}", "\u0000", "\ud800", "\u202e", ""]) {
      port.attributes.set(a, "title", value);
      assert.equal(port.attributes.get(a, "title"), value);
    }
  });

  it("refuses inline event handlers in any case (CWE-79)", () => {
    const { port } = fresh();
    const a = port.tree.create("a");
    for (const name of ["onclick", "ONCLICK", "onError", "on", "onx"]) {
      assert.throws(() => port.attributes.set(a, name, "alert(1)"), isInput("event-handler-attribute"), name);
    }
    // Negative control: a name that merely contains "on" later is fine.
    port.attributes.set(a, "data-on-click", "press");
    port.attributes.set(a, "aria-controls", "x");
  });

  it("refuses script URLs in URL attributes, however they are disguised (CWE-79)", () => {
    const { port } = fresh();
    const a = port.tree.create("a");
    const disguised = [
      "javascript:alert(1)",
      "JavaScript:alert(1)",
      " javascript:alert(1)",
      "java\tscript:alert(1)",
      "java\nscript:alert(1)",
      "\u0001javascript:alert(1)",
      "vbscript:msgbox",
      "data:text/html,<script>alert(1)</script>",
      "DATA:text/html,x",
    ];
    for (const name of URL_ATTRIBUTES) {
      for (const value of disguised) {
        assert.throws(() => port.attributes.set(a, name, value), isInput("script-url"), `${name}=${JSON.stringify(value)}`);
      }
    }
    // Negative controls: ordinary URLs, and script-looking text in non-URL attributes.
    for (const value of ["https://example.test/", "/path?javascript:no", "#javascript:", "mailto:a@b.c", "java-script:x"]) {
      port.attributes.set(a, "href", value);
      assert.equal(port.attributes.get(a, "href"), value);
    }
    port.attributes.set(a, "title", "javascript:alert(1)");
    assert.equal(isScriptUrl("javascript:x"), true);
    assert.equal(isScriptUrl("https:x"), false);
  });

  it("refuses malformed names and non-strings (CWE-20)", () => {
    const { port } = fresh();
    const a = port.tree.create("a");
    for (const name of ["", "a b", "a=b", "<a", "\"", "1x", "a\u0000"]) {
      assert.throws(() => port.attributes.set(a, name, "v"), isInput("attribute-name"), JSON.stringify(name));
    }
    assert.throws(() => port.attributes.set(a, "title", 5), isInput("not-a-string"));
    assert.throws(() => port.attributes.get(a, null), isInput("not-a-string"));
  });

  it("keeps prototype-ish names as plain attributes (CWE-1321)", () => {
    const { port } = fresh();
    const a = port.tree.create("a");
    for (const name of ["__proto__", "constructor", "prototype", "toString", "hasOwnProperty"]) {
      assert.equal(port.attributes.get(a, name), null, `${name} is absent before it is set`);
      port.attributes.set(a, name, "polluted");
      assert.equal(port.attributes.get(a, name), "polluted");
    }
    assert.equal({}.polluted, undefined);
    assert.equal(Object.prototype.constructor, Object);
  });

  it("budgets: attribute count, name and value bytes (CWE-770)", () => {
    const { port } = fresh({ maxAttributesPerElement: 2, maxNameBytes: 6, maxValueBytes: 3 });
    const a = port.tree.create("a");
    port.attributes.set(a, "x", "1");
    port.attributes.set(a, "y", "2");
    port.attributes.set(a, "y", "3"); // replacing does not count twice
    assert.throws(() => port.attributes.set(a, "z", "4"), (e) => e instanceof DomBudgetError && e.limit === "maxAttributesPerElement");
    assert.throws(() => port.attributes.set(a, "abcdefg", "1"), (e) => e instanceof DomBudgetError && e.limit === "maxNameBytes");
    assert.throws(() => port.attributes.set(a, "x", "1234"), (e) => e instanceof DomBudgetError && e.limit === "maxValueBytes");
    assert.equal(port.attributes.get(a, "x"), "1", "a refused write changed nothing");
  });
});

describe("dataset and style", () => {
  it("maps camelCase keys to data-* names", () => {
    const { port } = fresh();
    const a = port.tree.create("a");
    port.attributes.set(a, "data-on-click", "press");
    port.attributes.set(a, "data-mosaic-drop-key", "k");
    assert.equal(port.attributes.data(a, "onClick"), "press");
    assert.equal(port.attributes.data(a, "mosaicDropKey"), "k");
    assert.equal(port.attributes.data(a, "onActivate"), null);
  });

  it("refuses keys that are not plain camelCase (CWE-1321, CWE-20)", () => {
    const { port } = fresh();
    const a = port.tree.create("a");
    for (const key of ["__proto__", "", "On", "a-b", "a b", "1a", "a_b"]) {
      assert.throws(() => port.attributes.data(a, key), isInput("data-key"), JSON.stringify(key));
    }
  });

  it("setStyleText stores the style attribute", () => {
    const { port } = fresh();
    const a = port.tree.create("div");
    port.attributes.setStyleText(a, "position:absolute");
    assert.equal(port.attributes.get(a, "style"), "position:absolute");
  });
});

describe("forms", () => {
  it("reads defaults from attributes, then holds its own state", () => {
    const { port } = fresh();
    const { tree, attributes, forms } = port;
    const input = tree.create("input");
    attributes.set(input, "value", "initial");
    attributes.set(input, "checked", "");
    assert.equal(forms.read(input, "value"), "initial");
    assert.equal(forms.read(input, "checked"), true);
    forms.write(input, "value", "typed");
    forms.write(input, "checked", false);
    assert.equal(forms.read(input, "value"), "typed");
    assert.equal(forms.read(input, "checked"), false);
    assert.equal(attributes.get(input, "value"), "initial", "the attribute is the default, not the state");
    assert.equal(forms.read(tree.create("textarea"), "value"), "");
  });

  it("disabled and readOnly reflect their attributes", () => {
    const { port } = fresh();
    const { tree, attributes, forms } = port;
    const button = tree.create("button");
    assert.equal(forms.read(button, "disabled"), false);
    forms.write(button, "disabled", true);
    assert.equal(attributes.has(button, "disabled"), true);
    forms.write(button, "disabled", false);
    forms.write(button, "disabled", false);
    assert.equal(attributes.has(button, "disabled"), false);
    forms.write(button, "readOnly", true);
    assert.equal(attributes.has(button, "readonly"), true);
    assert.equal(forms.read(button, "readOnly"), true);
  });

  it("selection, direction, scroll and indeterminate", () => {
    const { port } = fresh();
    const input = port.tree.create("input");
    const { forms } = port;
    assert.equal(forms.read(input, "selectionStart"), 0);
    assert.equal(forms.read(input, "selectionDirection"), "none");
    assert.equal(forms.read(input, "indeterminate"), false);
    forms.write(input, "selectionStart", 2);
    forms.write(input, "selectionEnd", 5);
    forms.write(input, "selectionDirection", "backward");
    forms.write(input, "scrollTop", 40);
    forms.write(input, "indeterminate", true);
    assert.deepEqual(
      ["selectionStart", "selectionEnd", "selectionDirection", "scrollTop", "indeterminate"].map((f) => forms.read(input, f)),
      [2, 5, "backward", 40, true],
    );
  });

  it("refuses wrong types, unknown fields and huge values (CWE-20, CWE-770)", () => {
    const { port } = fresh({ maxValueBytes: 4 });
    const input = port.tree.create("input");
    const { forms } = port;
    const refused = [
      ["value", 5],
      ["checked", "yes"],
      ["disabled", 1],
      ["readOnly", null],
      ["indeterminate", undefined],
      ["selectionStart", -1],
      ["selectionEnd", 1.5],
      ["scrollTop", Number.NaN],
      ["selectionDirection", "up"],
    ];
    for (const [field, value] of refused) {
      assert.throws(() => forms.write(input, field, value), isInput("form-value"), field);
    }
    assert.throws(() => forms.write(input, "innerHTML", "<b>"), isInput("form-field"));
    assert.throws(() => forms.write(input, "value", "12345"), (e) => e instanceof DomBudgetError);
  });
});
