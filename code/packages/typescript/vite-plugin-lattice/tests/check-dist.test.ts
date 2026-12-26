/**
 * check-dist.test.ts — the built-output check, on in-memory files.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { checkDist, COMPILER_SYMBOLS } from "../check-dist.mjs";

function run(files: Array<{ name: string; text: string }>) {
  const info: string[] = [];
  const problems: string[] = [];
  const clean = checkDist(files, {
    info: (line: string) => info.push(line),
    problem: (line: string) => problems.push(line),
  });
  return { clean, info, problems };
}

describe("checkDist", () => {
  it("passes a bundle that carries only compiled CSS", () => {
    const result = run([{ name: "a.js", text: 'const css = ".lattice { color: red }";' }]);
    expect(result.clean).toBe(true);
    expect(result.problems).toEqual([]);
    expect(result.info).toHaveLength(1);
  });

  // Negative control: every symbol must be able to fail the check by itself.
  for (const symbol of COMPILER_SYMBOLS) {
    it(`fails a bundle containing ${symbol}`, () => {
      const result = run([
        { name: "ok.js", text: "1" },
        { name: "bad.js", text: `x="${symbol}"` },
      ]);
      expect(result.clean).toBe(false);
      expect(result.problems).toHaveLength(1);
      expect(result.problems[0]).toContain("bad.js");
      expect(result.info).toEqual([]);
    });
  }

  it("names the four symbols", () => {
    expect([...COMPILER_SYMBOLS]).toEqual(["GrammarLexer", "LexerError", "lattice_block", "mixin_definition"]);
    expect(Object.isFrozen(COMPILER_SYMBOLS)).toBe(true);
  });

  it("fails when there is no script to check", () => {
    expect(run([]).clean).toBe(false);
    expect(run([{ name: "index.html", text: "<p></p>" }]).clean).toBe(false);
  });
});
