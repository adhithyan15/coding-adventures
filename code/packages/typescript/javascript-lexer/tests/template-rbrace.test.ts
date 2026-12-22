/**
 * An unterminated template leaves the template modes at a bare `}` (#21923).
 *
 * In es2015–es2025, TEMPLATE_HEAD (`` `${ ``) switches the lexer into the
 * flat `template` mode. There a `}` is first tried as TEMPLATE_MIDDLE or
 * TEMPLATE_TAIL, and both patterns scan forward for a backtick or another
 * `${`. In an unterminated template neither exists, so each attempt reads to
 * the end of the input, fails, and the `}` falls back to RBRACE.
 *
 * The grammars answer that bare RBRACE with `set-mode div`:
 *
 *     on RBRACE in template     -> set-mode div
 *     on RBRACE in template_div -> set-mode div
 *
 * Without those rules the lexer stayed in `template` and repeated both
 * forward scans at every later `}`, so `` `${ `` followed by n braces cost
 * O(n²): 8,000 braces took 443 ms and 40,000 took 8 s.
 *
 *     input:  `${ } } } ... }        (n closing braces)
 *     tokens: TEMPLATE_HEAD, RBRACE × n, EOF
 *
 * The deterministic check is the mode after the bare RBRACE: in `div` a `/`
 * lexes as SLASH, but `template` inherits the default patterns, where REGEX
 * comes first, so `/x/` there would lex as one REGEX. The timing test backs
 * it up with bounds far from both complexity classes.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { tokenizeJavascript } from "../src/index.js";

const MODE_VERSIONS = [
  "es2015", "es2016", "es2017", "es2018", "es2019", "es2020",
  "es2021", "es2022", "es2023", "es2024", "es2025",
];

function types(source: string, version: string): string {
  return tokenizeJavascript(source, version).map((t) => t.type).join(" ");
}

describe("bare RBRACE in a template mode (#21923)", () => {
  it("switches to div, so a following /x/ is division, not a regex", () => {
    for (const v of MODE_VERSIONS) {
      expect(`${v} ${types("`${ } /x/", v)}`).toBe(
        `${v} TEMPLATE_HEAD RBRACE SLASH NAME SLASH EOF`,
      );
      expect(`${v} ${types("`${ a } /x/", v)}`).toBe(
        `${v} TEMPLATE_HEAD NAME RBRACE SLASH NAME SLASH EOF`,
      );
    }
  });

  // Positive control: a `}` that closes a substitution still lexes as
  // TEMPLATE_MIDDLE/TAIL.
  it("leaves valid templates unchanged", () => {
    const cases: Array<[string, string]> = [
      ["`${a}`", "TEMPLATE_HEAD NAME TEMPLATE_TAIL EOF"],
      ["`${}`", "TEMPLATE_HEAD TEMPLATE_TAIL EOF"],
      ["`x${a}y${b}z`", "TEMPLATE_HEAD NAME TEMPLATE_MIDDLE NAME TEMPLATE_TAIL EOF"],
      ["`${a}${b}`", "TEMPLATE_HEAD NAME TEMPLATE_MIDDLE NAME TEMPLATE_TAIL EOF"],
      ["`${a}` / 2", "TEMPLATE_HEAD NAME TEMPLATE_TAIL SLASH NUMBER EOF"],
      [
        "x = `${a}`; y = /re/g",
        "NAME EQUALS TEMPLATE_HEAD NAME TEMPLATE_TAIL SEMICOLON NAME EQUALS REGEX EOF",
      ],
      ["f`x${a}y`", "NAME TEMPLATE_HEAD NAME TEMPLATE_TAIL EOF"],
    ];
    for (const v of MODE_VERSIONS) {
      for (const [source, want] of cases) {
        expect(`${v} ${source} ${types(source, v)}`).toBe(`${v} ${source} ${want}`);
      }
    }
  });

  /** Lex `${ + n braces, check the stream, and return milliseconds. */
  function lexUnterminated(version: string, n: number): number {
    const start = performance.now();
    const tokens = tokenizeJavascript("`${" + "}".repeat(n), version);
    const elapsed = performance.now() - start;
    expect(tokens.length).toBe(n + 2);
    expect(tokens[0].type).toBe("TEMPLATE_HEAD");
    expect(tokens.slice(1, n + 1).every((t) => t.type === "RBRACE")).toBe(true);
    expect(tokens[n + 1].type).toBe("EOF");
    return elapsed;
  }

  // Linear is about 0.1 s at 40,000 braces and 0.3–0.7 s at 100,000.
  // Without the rules the 40,000-brace probe took 8 s, and 100,000 would
  // take about a minute. The probe runs first so a regression fails in
  // seconds; the bounds (3 s, 10 s) sit far from both classes.
  it("lexes `${ followed by 100,000 braces in linear time", () => {
    for (const v of MODE_VERSIONS) {
      const probe = lexUnterminated(v, 40_000);
      expect(probe).toBeLessThan(3_000);
      const full = lexUnterminated(v, 100_000);
      expect(full).toBeLessThan(10_000);
    }
  });
});
