/**
 * Selector-combinator regression tests (GitHub issue #21009).
 *
 * CSS gives whitespace meaning inside a selector:
 *
 *     .a .b    descendant combinator  (a .b somewhere below an .a)
 *     .a.b     compound selector      (one element carrying both classes)
 *
 * Lattice's lexer skips whitespace, so the parser sees `.a` `.b` in both
 * cases.  These tests pin the *complete* output selector, because the earlier
 * "both class names occur" assertions accepted the corrupted `.a.b`.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { transpileLattice } from "../src/index.js";

/** Transpile `<selector> { color: red; }` and return only the selector text. */
function selectorOf(selector: string, options = {}): string {
  const css = transpileLattice(`${selector} { color: red; }`, options);
  return css.slice(0, css.indexOf("{")).trim();
}

/** Collapse every whitespace run to one space and tidy combinator spacing. */
function normalize(selector: string): string {
  return selector
    .replace(/\/\*[\s\S]*?\*\//g, " ")
    .replace(/\s*([>+~,])\s*/g, " $1 ")
    .replace(/\s+/g, " ")
    .replace(/ , /g, ", ")
    .trim();
}

describe("selector combinators (#21009)", () => {
  const cases: Array<[string, string, string]> = [
    ["descendant", ".a .b", ".a .b"],
    ["descendant chain", ".a .b .c", ".a .b .c"],
    ["child", ".a > .b", ".a > .b"],
    ["child without spaces", ".a>.b", ".a > .b"],
    ["adjacent sibling", ".a + .b", ".a + .b"],
    ["general sibling", ".a ~ .b", ".a ~ .b"],
    ["compound", ".a.b", ".a.b"],
    ["compound of three", ".a.b.c", ".a.b.c"],
    ["type + class compound", "div.a", "div.a"],
    ["type descendant class", "div .a", "div .a"],
    ["type descendant type", "pre code", "pre code"],
    ["id descendant", "#x .a", "#x .a"],
    ["attribute compound", ".a[data-x]", ".a[data-x]"],
    ["attribute descendant", ".a [data-x]", ".a [data-x]"],
    ["attribute value descendant", '.a [data-x="1"]', '.a [data-x="1"]'],
    ["pseudo compound", ".a:hover", ".a:hover"],
    ["pseudo descendant", ".a :hover", ".a :hover"],
    ["pseudo-element compound", ".a::before", ".a::before"],
    ["pseudo-element descendant", ".a ::before", ".a ::before"],
    ["functional pseudo compound", ".a:not(.b)", ".a:not(.b)"],
    ["descendant inside :not()", ".a:not(.b .c)", ".a:not(.b .c)"],
    ["compound inside :not()", ".a:not(.b.c)", ".a:not(.b.c)"],
    ["multiple spaces collapse", ".a     .b", ".a .b"],
    ["newlines collapse", ".a\n\n  .b", ".a .b"],
    ["tabs collapse", ".a\t\t.b", ".a .b"],
    ["comment between", ".a /* x */ .b", ".a .b"],
    ["comment without spaces separates", ".a/* x */.b", ".a .b"],
    ["line comment between", ".a // x\n .b", ".a .b"],
    ["mixed combinators", ".a .b > .c + .d ~ .e.f", ".a .b > .c + .d ~ .e.f"],
    ["star descendant", ".a *", ".a *"],
    ["star compound", "*.a", "*.a"],
  ];

  for (const [name, input, expected] of cases) {
    it(`preserves ${name}: ${input}`, () => {
      expect(selectorOf(input)).toBe(expected);
    });
    it(`preserves ${name} when minified: ${input}`, () => {
      expect(selectorOf(input, { minified: true })).toBe(expected);
    });
  }

  it("keeps selector lists distinct and per-member structure intact", () => {
    expect(selectorOf(".a .b, .c.d, e > f")).toBe(".a .b, .c.d, e > f");
    expect(selectorOf(".a .b, .c.d", { minified: true })).toBe(".a .b,.c.d");
  });

  it("handles a selector list split across lines", () => {
    expect(selectorOf(".a .b,\n.c .d")).toBe(".a .b, .c .d");
  });

  describe("nesting", () => {
    it("keeps `.a { .b {} }` as a nested descendant rule", () => {
      const css = transpileLattice(".a { .b { color: red; } }");
      expect(css).toBe(".a {\n  .b {\n    color: red;\n  }\n}\n");
    });

    it("keeps `&.b` as a compound", () => {
      const css = transpileLattice(".a { &.b { color: red; } }");
      expect(css).toBe(".a {\n  &.b {\n    color: red;\n  }\n}\n");
    });

    it("keeps `& .b` as a descendant", () => {
      const css = transpileLattice(".a { & .b { color: red; } }");
      expect(css).toBe(".a {\n  & .b {\n    color: red;\n  }\n}\n");
    });

    it("keeps `& > .b` and `&:hover`", () => {
      const css = transpileLattice(".a { & > .b { color: red; } &:hover { color: blue; } }");
      expect(css).toContain("& > .b {");
      expect(css).toContain("&:hover {");
    });
  });

  describe("variables in selectors", () => {
    it("keeps descendant spaces around an interpolated type selector", () => {
      const css = transpileLattice("$t: section;\n.list $t .x { color: red; }");
      expect(css.startsWith(".list section .x {")).toBe(true);
    });
  });

  describe("consumer fixture: nested elements vs one element with both classes", () => {
    const source = `
      .site-header .shell { max-width: 60rem; }
      .site-header.shell { padding: 0; }
    `;

    it("emits two rules with different selectors", () => {
      const css = transpileLattice(source);
      expect(css).toContain(".site-header .shell {");
      expect(css).toContain(".site-header.shell {");
      expect(css.indexOf(".site-header .shell")).toBeLessThan(css.indexOf(".site-header.shell"));
    });

    it("matches the products stylesheet shape", () => {
      const css = transpileLattice(
        ".site-header .shell { display: flex; }\n.hero .shell .title { margin: 0; }\n",
      );
      expect(css).toBe(
        ".site-header .shell {\n  display: flex;\n}\n\n.hero .shell .title {\n  margin: 0;\n}\n",
      );
    });
  });

  describe("selector-equivalence property", () => {
    // Every selector below is valid plain CSS.  Transpiling must not change
    // its meaning, i.e. after whitespace/combinator normalization the output
    // selector equals the input selector.
    const corpus = [
      ".a", ".a .b", ".a.b", ".a > .b", ".a + .b", ".a ~ .b", "div .a", "div.a",
      ".a [data-x]", ".a[data-x]", ".a :hover", ".a:hover", "a:not(.b) .c",
      "ul li a", "ul > li > a", "h1, h2 .x, h3.y", "#id .c.d > e", ".a::after",
      "*", "* *", "*.a *", ".a .b .c .d .e", 'a[href^="http"] span',
      "input:checked + label", ".a:nth-child(2n + 1) .b", "html body .main .x",
    ];
    for (const sel of corpus) {
      it(`transpile preserves selector semantics: ${sel}`, () => {
        for (const minify of [false, true]) {
          const out = selectorOf(sel, { minified: minify });
          expect(normalize(out)).toBe(normalize(sel));
        }
      });
    }
  });
});
