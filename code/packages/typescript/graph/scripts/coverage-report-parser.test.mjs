import test from "node:test";
import assert from "node:assert/strict";
import { parseCoverageReport } from "./coverage-report-parser.mjs";

const fixture = (prefix, extra = "") => `${prefix} tests 1\n${prefix} fail 0\n${prefix} start of coverage report\n${prefix} file      | line % | branch % | funcs % | uncovered lines\n${prefix} graph.js  |  96.00 |    95.00 | 100.00 |\n${extra}${prefix} all files |  96.00 |    95.00 | 100.00 |\n${prefix} end of coverage report\n`;

test("parses Node 22 and Node 24 report fixtures", () => {
  for (const prefix of ["#", "ℹ"]) {
    const parsed = parseCoverageReport(fixture(prefix));
    assert.deepEqual(parsed.rows, [{ file: "graph.js", lines: 96, branches: 95 }]);
    assert.equal(parsed.lines, 96);
    assert.equal(parsed.branches, 95);
  }
});

test("rejects incomplete, duplicate, malformed, or ambiguous report data", () => {
  const cases = [
    fixture("ℹ").replace("end of coverage report", "end missing"),
    `${fixture("ℹ")}ℹ start of coverage report\n`,
    `${fixture("ℹ")}ℹ end of coverage report\n`,
    fixture("ℹ", "ℹ all files | 96 | 95 |\n"),
    fixture("ℹ", "ℹ graph.js | nope | 95 |\n"),
    fixture("ℹ", "ℹ graph.js | 96 |\n"),
    fixture("ℹ", "ℹ graph.js | 96 | 95 |\n"),
    fixture("ℹ").replace("ℹ graph.js  |  96.00 |    95.00", "ℹ ../dependency.js | 96.00 | 95.00"),
  ];
  for (const input of cases) assert.throws(() => parseCoverageReport(input), /coverage report:/);
});
