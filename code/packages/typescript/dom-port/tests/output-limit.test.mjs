// CWE-770 / CWE-400: what one call returns is bounded, not only what one call
// stores. Many nodes can share one stored string, so reading them back could
// build a result far larger than anything that was ever passed in: 380 nodes
// sharing 4 MiB gave 531 million characters and a gigabyte of memory, and past
// the engine's string limit an untyped RangeError.
import { describe, it } from "node:test";
import assert from "node:assert/strict";

import { DomBudgetError, createDomBudget, createRecordingDom } from "../dist/index.js";

const overOutput = (error) => error instanceof DomBudgetError && error.limit === "maxTextOutputBytes";

/** A host with `count` <p>, each holding one text node of `text`. */
function filled(count, text, overrides = {}) {
  const { port, control } = createRecordingDom({ budget: createDomBudget(overrides) });
  const host = port.tree.create("div");
  port.tree.append(port.tree.documentRoot(), host);
  for (let i = 0; i < count; i++) {
    const p = port.tree.create("p");
    port.tree.setText(p, text);
    port.tree.append(host, p);
  }
  return { port, control, host };
}

describe("CWE-770: tree.text is bounded in total", () => {
  for (const [label, count, text] of [
    // The reviewer used 200 and 380 nodes; 8 are already twice the limit, and
    // every setText measures 4 MiB, which is slow under coverage.
    ["nodes sharing 4 MiB of ASCII", 8, "a".repeat(4 * 1024 * 1024)],
    ["nodes sharing 4 MiB of three-byte characters", 8, "\u4e2d".repeat(1398101)],
  ]) {
    it(`refuses ${label}, typed, measuring nothing again`, () => {
      const { port, control, host } = filled(count, text);
      const measured = control.measuredChars();
      assert.throws(() => port.tree.text(host), overOutput);
      // Lengths were stored by setText: reading costs one step a node.
      assert.equal(control.measuredChars(), measured);
    });
  }

  it("counts bytes of UTF-8: a total at the limit is returned, one over is refused", () => {
    const exact = filled(3, "é\u4e2d", { maxTextOutputBytes: 15 });
    assert.equal(exact.port.tree.text(exact.host), "é\u4e2dé\u4e2dé\u4e2d");
    const over = filled(3, "é\u4e2d", { maxTextOutputBytes: 14 });
    assert.throws(() => over.port.tree.text(over.host), overOutput);
  });

  it("a node's stored length follows its text", () => {
    const { port, host } = filled(1, "a".repeat(100), { maxTextOutputBytes: 10 });
    assert.throws(() => port.tree.text(host), overOutput);
    port.tree.setText(host, "short");
    assert.equal(port.tree.text(host), "short");
  });

  it("the default is 16 MiB", () => {
    assert.equal(createDomBudget().maxTextOutputBytes, 16 * 1024 * 1024);
  });
});

describe("CWE-770: control.outline is bounded in total", () => {
  it("refuses text nodes sharing a large string", () => {
    const { control, host } = filled(8, "a".repeat(64 * 1024), { maxTextOutputBytes: 256 * 1024 });
    assert.throws(() => control.outline(host), overOutput);
  });

  it("refuses attribute values sharing a large string", () => {
    const { port, control } = createRecordingDom({ budget: createDomBudget({ maxTextOutputBytes: 256 * 1024 }) });
    const value = "a".repeat(64 * 1024);
    const host = port.tree.create("div");
    for (let i = 0; i < 40; i++) port.attributes.set(host, `data-a${i}`, value);
    assert.throws(() => control.outline(host), overOutput);
  });

  /** The outline of a tree with indentation, an escape, an attribute and a shadow. */
  const sample = (maxTextOutputBytes) => {
    const { port, control } = createRecordingDom({ budget: createDomBudget({ maxTextOutputBytes }) });
    const host = port.tree.create("div");
    port.attributes.set(host, "title", 'é"\n');
    const inner = port.tree.create("p");
    port.tree.setText(inner, "\u0001x");
    port.tree.append(host, inner);
    port.components.attachShadow(host);
    return { control, host };
  };

  it("negative control: at exactly its own size it is returned, one byte less is refused", () => {
    const whole = sample(1000);
    const text = whole.control.outline(whole.host);
    const size = Buffer.byteLength(text, "utf8");
    assert.match(text, /^<div title=/);
    const exact = sample(size);
    assert.equal(exact.control.outline(exact.host), text);
    const short = sample(size - 1);
    assert.throws(() => short.control.outline(short.host), overOutput);
  });

  it("a value too large on its own is refused before it is escaped", () => {
    const { port, control } = createRecordingDom({ budget: createDomBudget({ maxTextOutputBytes: 100 }) });
    const host = port.tree.create("div");
    port.attributes.set(host, "title", "\u0001".repeat(1000));
    const measured = control.measuredChars();
    assert.throws(() => control.outline(host), overOutput);
    assert.ok(control.measuredChars() - measured <= 10, "only the tag was measured");
  });

  it("a text node too large on its own is refused before it is escaped", () => {
    const { control, host } = filled(1, "\u0001".repeat(1000), { maxTextOutputBytes: 100 });
    const measured = control.measuredChars();
    assert.throws(() => control.outline(host), overOutput);
    assert.ok(control.measuredChars() - measured <= 40, "the node itself is not measured");
  });
});
