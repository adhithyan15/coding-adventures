/**
 * The TAP port (src/tap-out.ts): nothing that varies can start a line of its
 * own, and diagnostics never travel through it.
 */
import { describe, it } from "node:test";
import { expect } from "../dist/matchers.js";
import { Suite } from "../dist/harness.js";
import { tapText } from "../dist/tap-out.js";
import { pass, fail } from "../dist/verdict.js";

// Every character some reader treats as a line break, then a forged point.
const BREAKS = ["\n", "\r", "\r\n", "\u0085", "\u2028", "\u2029", "\u000b", "\u000c"];
const anyBreak = /[\n\r\u000b\u000c\u0085\u2028\u2029]/;

const lines = (use: (out: ReturnType<typeof tapText>) => void): string[] => {
  const out: string[] = [];
  use(tapText((line) => out.push(line)));
  return out;
};

describe("TAP injection (CWE-117)", () => {
  it("an invalid test id cannot forge a line through Suite.run", async () => {
    for (const br of BREAKS) {
      const suite = new Suite();
      suite.add(`x${br}ok 1 - forged`, () => pass());
      const written: string[] = [];
      const summary = await suite.run({ tap: tapText((line) => written.push(line)) });
      expect(summary.bailed).toBe(true);
      expect(written).toEqual(summary.tapOutput);
      expect(written.length).toBe(4);
      expect(written[3].startsWith("Bail out! invalid test id x\\u")).toBe(true);
      expect(written.some((line) => anyBreak.test(line))).toBe(false);
      expect(written.some((line) => line.startsWith("ok "))).toBe(false);
    }
  });

  it("no record's id, lane or message can start a new line", () => {
    for (const br of BREAKS) {
      const hostile = `a${br}ok 9 - forged`;
      const written = lines((out) => {
        out.header(hostile, 1n);
        out.ok(1, hostile);
        out.notOk(2, hostile, hostile, hostile);
        out.bail("DuplicateTestId", hostile);
      });
      expect(written.length).toBe(10);
      expect(written.some((line) => anyBreak.test(line))).toBe(false);
      expect(written.some((line) => line.startsWith("ok 9"))).toBe(false);
    }
  });

  it("escapes as host-report does, and leaves legal ids alone", () => {
    expect(lines((out) => out.ok(1, "a.b_c/d-9"))).toEqual(["ok 1 - a.b_c/d-9"]);
    expect(lines((out) => out.ok(1, "a\\b\u202e\ud800##[x"))).toEqual([
      "ok 1 - a\\\\b\\u202e\\ud800#\\u0023[x",
    ]);
    expect(lines((out) => out.bail("InvalidFailureId", null))).toEqual(["Bail out! invalid failure id"]);
  });

  it("panics go to the report port, never to the TAP port", async () => {
    const suite = new Suite();
    suite.add("boom", () => {
      throw new Error("SECRET");
    });
    suite.add("fine", () => fail("not-deep-equal", "m"));
    const tap: string[] = [];
    const problems: string[] = [];
    await suite.run({
      tap: tapText((line) => tap.push(line)),
      report: { info: () => {}, problem: (line) => problems.push(line) },
    });
    expect(tap.join("\n")).not.toContain("SECRET");
    expect(problems.join("\n")).toContain("SECRET");
  });
});
