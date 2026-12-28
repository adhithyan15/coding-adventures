/** Negative controls for the coverage gate, on in-memory reports. */
import { describe, it } from "node:test";
import * as assert from "node:assert/strict";

import { judge } from "./coverage_gate_core.mjs";

const source = { name: "src/a.ts", built: "dist/a.js", text: "export const a = 1;" };
const report = (lf: number, lh: number, brf: number, brh: number, path = "dist/a.js"): string =>
  `TN:\nSF:${path}\nLF:${lf}\nLH:${lh}\nBRF:${brf}\nBRH:${brh}\nend_of_record\n`;

describe("the per-file coverage gate", () => {
  it("passes a file at the floor, on either path separator", () => {
    assert.deepEqual(judge(report(100, 95, 100, 95), [source]), []);
    assert.deepEqual(judge(report(1, 1, 1, 1, "dist\\a.js"), [source]), []);
  });

  it("fails an empty report and an empty source list", () => {
    assert.deepEqual(judge("", [source]), ["the coverage report is empty", "src/a.ts: not in the coverage report"]);
    assert.deepEqual(judge(report(1, 1, 1, 1), []), ["no sources to judge"]);
  });

  it("holds each floor per file", () => {
    assert.deepEqual(judge(report(100, 94, 100, 100), [source]), ["src/a.ts: line coverage 94.00% is under 95%"]);
    assert.deepEqual(judge(report(100, 100, 100, 94), [source]), ["src/a.ts: branch coverage 94.00% is under 95%"]);
  });

  it("fails a source the report does not mention", () => {
    const other = { ...source, name: "src/b.ts", built: "dist/b.js" };
    assert.deepEqual(judge(report(1, 1, 1, 1), [source, other]), ["src/b.ts: not in the coverage report"]);
  });

  it("fails a file in src/ that is not TypeScript", () => {
    const stray = { ...source, name: "src/a.js" };
    assert.deepEqual(judge(report(1, 1, 1, 1), [stray]), ["src/a.js: not a .ts file, so nothing would measure it"]);
  });

  it("fails absent, zero, blank and non-integer counts", () => {
    assert.deepEqual(judge("SF:dist/a.js\n", [source]), ["src/a.ts: no line counts", "src/a.ts: no branch counts"]);
    assert.deepEqual(judge(report(0, 0, 0, 0), [source]), ["src/a.ts: no line counts", "src/a.ts: no branch counts"]);
    for (const value of ["", " ", "1.5", "-1", "1e3", "x"]) {
      for (const [key, label] of [["LF", "line"], ["LH", "line"], ["BRF", "branch"], ["BRH", "branch"]]) {
        const text = report(1, 1, 1, 1).replace(`${key}:1`, `${key}:${value}`);
        assert.deepEqual(judge(text, [source]), [`src/a.ts: no ${label} counts`], `${key}:${value}`);
      }
    }
  });

  it("fails more hit than found", () => {
    assert.deepEqual(judge(report(1, 2, 1, 1), [source]), ["src/a.ts: impossible line counts, 2 hit of 1"]);
    assert.deepEqual(judge(report(1, 1, 1, 2), [source]), ["src/a.ts: impossible branch counts, 2 hit of 1"]);
  });

  it("fails a file or a count written twice", () => {
    const twice = report(100, 1, 1, 1) + report(1, 1, 1, 1);
    assert.deepEqual(judge(twice, [source]), ["dist/a.js: reported twice"]);
    const recount = report(100, 1, 1, 1).replace("LH:1\n", "LH:1\nLH:100\n");
    assert.deepEqual(judge(recount, [source]), ["dist/a.js: LH written twice"]);
  });

  it("fails a coverage-ignore comment", () => {
    for (const marker of ["node:coverage disable", "c8 ignore next", "istanbul ignore next"]) {
      const hidden = { ...source, text: `/* ${marker} */` };
      assert.deepEqual(judge(report(1, 1, 1, 1), [hidden]), ["src/a.ts: a coverage-ignore comment"]);
    }
  });

  it("ignores counts outside a record", () => {
    assert.deepEqual(judge(report(1, 1, 1, 1) + "LH:9\n", [source]), []);
  });
});
