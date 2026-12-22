// CWE-178: attribute names are ASCII case-insensitive, as they are on HTML
// elements in a browser. Selectors lower-case the name they ask for, so names
// must be stored the same way or `[viewBox]` can never match.
import { sameNodes } from "./same-nodes.mjs";
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { createDomBudget, createRecordingDom } from "../dist/index.js";

function world() {
  const { port, control } = createRecordingDom({ budget: createDomBudget() });
  const node = port.tree.create("svg");
  port.tree.append(port.tree.documentRoot(), node);
  const find = (selector) => port.tree.queryAll(port.tree.documentRoot(), selector);
  return { port, control, node, find };
}

describe("CWE-178: attribute names ignore ASCII case", () => {
  it("[viewBox] matches, however either side is written", () => {
    const { port, node, find } = world();
    port.attributes.set(node, "viewBox", "0 0 1 1");
    for (const selector of ["[viewBox]", "[viewbox]", "[VIEWBOX]", '[viewBox="0 0 1 1"]']) {
      sameNodes(find(selector), [node], selector);
    }
    assert.deepEqual(find("[viewBo]"), [], "negative control: another name");
    assert.deepEqual(find('[viewBox="0 0 1 2"]'), [], "negative control: another value");
  });

  it("is one attribute to every operation", () => {
    const { port, control, node } = world();
    port.attributes.set(node, "viewBox", "a");
    port.attributes.set(node, "VIEWBOX", "b");
    assert.equal(port.attributes.get(node, "viewBox"), "b");
    assert.equal(port.attributes.has(node, "ViewBox"), true);
    assert.match(control.outline(node), /^<svg viewbox="b">$/);
    port.attributes.remove(node, "vIEWbOX");
    assert.equal(port.attributes.has(node, "viewbox"), false);
  });

  it("CLASS, ID and DISABLED are class, id and disabled", () => {
    const { port, node, find } = world();
    port.attributes.set(node, "CLASS", "a");
    port.attributes.set(node, "Id", "i");
    port.attributes.set(node, "DISABLED", "");
    sameNodes(find("#i.a"), [node]);
    assert.equal(port.forms.read(node, "disabled"), true);
    port.attributes.remove(node, "Class");
    assert.deepEqual(find(".a"), []);
  });

  it("only ASCII folds: the Kelvin sign is not `k`", () => {
    const { port, node } = world();
    port.attributes.set(node, "data-k", "v");
    assert.equal(port.attributes.get(node, "data-\u212a"), null);
    assert.equal(port.attributes.has(node, "data-\u212a"), false);
    assert.throws(() => port.attributes.set(node, "data-\u212a", "w"));
  });
});

describe("CWE-178: tag names fold ASCII letters only", () => {
  it("the Kelvin sign is not a k", () => {
    const { port } = createRecordingDom({ budget: createDomBudget() });
    const root = port.tree.documentRoot();
    const kbd = port.tree.create("kbd");
    port.tree.append(root, kbd);
    assert.deepEqual(port.tree.byTagName(root, "\u212Abd"), []);
    // Negative control: ASCII case is still folded.
    sameNodes(port.tree.byTagName(root, "KbD"), [kbd]);
    sameNodes(port.tree.byTagName(root, "kbd"), [kbd]);
  });
});
