// CWE-79: SVG animation elements write URLs into other attributes. `<set
// attributeName="href" to="javascript:…">` is a script URL in a `to`. The
// recording DOM makes HTML elements only, but a later real adapter might not.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomInputError, createDomBudget, createRecordingDom } from "../dist/index.js";

const scriptUrl = (error) => error instanceof DomInputError && error.code === "script-url";

function element(name) {
  const { port } = createRecordingDom({ budget: createDomBudget() });
  return { port, node: port.tree.create(name) };
}

describe("CWE-79: animation values are URL attributes on animation elements", () => {
  for (const name of ["set", "animate", "animatetransform", "animatemotion", "animatecolor"]) {
    for (const attribute of ["to", "from", "by", "values", "To", "VALUES"]) {
      it(`refuses a script URL in ${name} ${attribute}`, () => {
        const { port, node } = element(name);
        for (const value of ["javascript:alert(1)", " JaVa\tScRiPt:x", "data:text/html,x", "vbscript:x"]) {
          assert.throws(() => port.attributes.set(node, attribute, value), scriptUrl);
        }
        assert.equal(port.attributes.has(node, attribute), false, "nothing was stored");
      });
    }
  }

  it("refuses a script URL anywhere in a `values` list", () => {
    const { port, node } = element("animate");
    for (const value of ["a.png;javascript:alert(1)", "0; ; data:text/html;base64,AA", "#a;\njavascript:x;#b"]) {
      assert.throws(() => port.attributes.set(node, "values", value), scriptUrl);
    }
  });

  it("negative control: ordinary animation values, and the same names elsewhere, are accepted", () => {
    const { port, node } = element("animate");
    port.attributes.set(node, "from", "0");
    port.attributes.set(node, "to", "#target");
    port.attributes.set(node, "values", "0;50;100;https://example.org/a.png");
    port.attributes.set(node, "dur", "javascript: is only text here");
    const other = element("div");
    other.port.attributes.set(other.node, "to", "data: a label");
    other.port.attributes.set(other.node, "values", "javascript: a lesson title");
  });
});
