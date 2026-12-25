/** Negative controls for the coverage gate, on in-memory reports. */
import { describe, it } from "node:test";
import { expect } from "../dist/matchers.js";
// @ts-ignore: a plain module with no types
import { judge, hasCode } from "./coverage_gate_core.mjs";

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
