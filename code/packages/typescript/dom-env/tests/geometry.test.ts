/**
 * # Is the box what jsdom says it is? (BR05 §8)
 *
 * jsdom has no layout either, so it is the oracle for
 * `getBoundingClientRect`. It is not installed here: its answers are a
 * checked-in golden, written by `fixtures/geometry-golden.mjs`. That makes
 * this a regression test against what jsdom answered, not a live comparison.
 */
import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { readFileSync } from "node:fs";
import { SVG_NAMESPACE } from "../src/index.js";
import { env } from "./support.js";

interface Case {
  readonly tag: string;
  readonly attributes: Record<string, string>;
  readonly attached: boolean;
  readonly svg: boolean;
  readonly rect: Record<string, number>;
}
interface Golden {
  readonly jsdom: string;
  readonly fields: string[];
  readonly cases: Case[];
}

const golden: Golden = JSON.parse(
  readFileSync(new URL("../../tests/fixtures/geometry.jsdom.json", import.meta.url), "utf8"),
);

/** The cases of `expected` that dom-env answers differently. */
function differences(expected: Golden): string[] {
  const window = env() as any;
  return expected.cases.flatMap((one, index) => {
    const element = one.svg
      ? window.document.createElementNS(SVG_NAMESPACE, one.tag)
      : window.document.createElement(one.tag);
    for (const [name, value] of Object.entries(one.attributes)) element.setAttribute(name, value);
    if (one.attached) window.document.body.appendChild(element);
    const rect = element.getBoundingClientRect();
    const same = expected.fields.every((field) => rect[field] === one.rect[field]);
    return same ? [] : [`${index} ${one.tag}`];
  });
}

describe("getBoundingClientRect", () => {
  it("answers as jsdom did, for every case", () => {
    expect([golden.cases.length > 5, golden.fields.length]).toEqual([true, 8]);
    expect(differences(golden)).toEqual([]);
  });

  it("negative control: one changed number is noticed", () => {
    const changed: Golden = structuredClone(golden);
    changed.cases[2].rect.width = 100;
    expect(differences(changed)).toEqual(["2 div"]);
  });

  it("cannot be changed, and needs an element", () => {
    const window = env() as any;
    const div = window.document.createElement("div");
    const rect = div.getBoundingClientRect();
    expect(Object.isFrozen(rect)).toBe(true);
    expect(() => (rect.width = 1)).toThrow(TypeError);
    expect(() => div.getBoundingClientRect.call({})).toThrow(TypeError);
  });
});
