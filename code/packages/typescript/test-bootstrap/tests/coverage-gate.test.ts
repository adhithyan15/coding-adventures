/** Negative controls for the coverage gate, on in-memory reports. */
import { describe, it } from "node:test";
import { expect } from "../dist/matchers.js";
// @ts-ignore: a plain module with no types
import { judge, hasCode, normalisePath } from "./coverage_gate_core.mjs";

const source = { name: "src/a.ts", text: "export const a = 1;", built: "dist/a.js", javascript: "export const a = 1;" };
const report = (lf: number, lh: number, brf: number, brh: number, path = "dist/a.js"): string =>
  `TN:\nSF:${path}\nLF:${lf}\nLH:${lh}\nBRF:${brf}\nBRH:${brh}\nend_of_record\n`;

describe("the per-file coverage gate", () => {
  it("passes a file at the floor, on either path separator", () => {
    expect(judge(report(100, 95, 100, 95), [source])).toEqual([]);
    expect(judge(report(1, 1, 0, 0, "dist\\a.js"), [source])).toEqual([]);
  });

  it("negative control: an empty report fails", () => {
    expect(judge("", [source])).toEqual(["the coverage report is empty", "src/a.ts: not in the coverage report"]);
    expect(judge(report(1, 1, 1, 1), [])).toEqual(["no sources to judge"]);
  });

  it("negative control: each floor is per file", () => {
    expect(judge(report(100, 94, 100, 100), [source])).toEqual(["src/a.ts: line coverage 94.00% is under 95%"]);
    expect(judge(report(100, 100, 100, 94), [source])).toEqual(["src/a.ts: branch coverage 94.00% is under 95%"]);
    const other = { ...source, name: "src/b.ts", built: "dist/b.js" };
    expect(judge(report(1, 1, 1, 1), [source, other])).toEqual(["src/b.ts: not in the coverage report"]);
    expect(judge("SF:dist/a.js\n", [source])).toEqual(["src/a.ts: no line counts", "src/a.ts: no branch counts"]);
  });

  it("negative control: zero measured lines for a file with code fails", () => {
    expect(judge(report(0, 0, 0, 0), [source])).toEqual(["src/a.ts: no lines were measured"]);
    const empty = { ...source, javascript: "export {};" };
    expect(judge(report(0, 0, 0, 0), [empty])).toEqual([]);
  });

  it("negative control: a blank or non-integer count fails", () => {
    const counts = (key: string, value: string): string => report(1, 1, 1, 1).replace(`${key}:1`, `${key}:${value}`);
    for (const value of ["", " ", "1.5", "-1", "1e3", "x"]) {
      for (const [key, label] of [["LF", "line"], ["LH", "line"], ["BRF", "branch"], ["BRH", "branch"]]) {
        expect(judge(counts(key, value), [source])).toEqual([`src/a.ts: no ${label} counts`]);
      }
    }
  });

  it("negative control: a file reported twice fails", () => {
    const twice = report(100, 1, 1, 1) + report(1, 1, 1, 1);
    expect(judge(twice, [source])).toEqual(["dist/a.js: reported twice"]);
  });

  it("negative control: more hits than found fails", () => {
    expect(judge(report(100, 101, 1, 1), [source])).toEqual(["dist/a.js: more lines hit than found"]);
    expect(judge(report(1, 1, 100, 101), [source])).toEqual(["dist/a.js: more branches hit than found"]);
    const functions = report(1, 1, 1, 1).replace("end_of_record", "FNF:1\nFNH:2\nend_of_record");
    expect(judge(functions, [source])).toEqual(["dist/a.js: more functions hit than found"]);
  });

  it("negative control: a count repeated within one record fails", () => {
    for (const key of ["LF", "LH", "BRF", "BRH", "FNF", "FNH"]) {
      const twice = report(1, 1, 1, 1).replace("end_of_record", `${key}:1\n${key}:1\nend_of_record`);
      expect(judge(twice, [source])).toContain(`dist/a.js: ${key} given twice`);
    }
  });

  it("negative control: a record ends at end_of_record", () => {
    // A late LH would otherwise repair a file that reported no line hits.
    const late = report(100, 100, 1, 1).replace("LH:100\n", "") + "LH:100\n";
    expect(judge(late, [source])).toEqual(["LH outside a record", "src/a.ts: no line counts"]);
    expect(judge(report(1, 1, 1, 1) + "end_of_record\n", [source])).toEqual(["end_of_record outside a record"]);
  });

  it("negative control: another spelling of a path is the same file", () => {
    for (const path of ["./dist/a.js", ".\\dist\\a.js", "dist//a.js", "dist/./a.js", "dist/sub/../a.js"]) {
      expect(judge(report(1, 1, 1, 1) + report(100, 1, 1, 1, path), [source])).toContain("dist/a.js: reported twice");
      expect(judge(report(1, 1, 1, 1, path), [source])).toEqual([]);
    }
    expect(normalisePath("/a/b.js")).toBe("/a/b.js");
    expect(normalisePath("../../a.js")).toBe("../../a.js");
  });

  it("negative control: an ignore comment fails", () => {
    const hidden = { ...source, text: "/* node:coverage disable */" };
    expect(judge(report(1, 1, 1, 1), [hidden])).toEqual(["src/a.ts: a coverage-ignore comment"]);
  });

  it("excuses only a source that compiles to nothing", () => {
    expect(hasCode("export {};\n//# sourceMappingURL=a.js.map")).toBe(false);
    expect(hasCode("/** doc */\nexport {};")).toBe(false);
    expect(hasCode('export * from "./x.js";')).toBe(true);
  });
});
