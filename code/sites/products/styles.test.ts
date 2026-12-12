/**
 * styles.test.ts — the Lattice pilot (FM04 9.7, issue #21011).
 *
 * tokens.lattice replaced the `:root` token block and the dark-scheme override
 * that used to open products.css.  A stylesheet that merely compiles is not
 * evidence that it still styles the site, so these tests compare the compiled
 * rules with the original ones (kept verbatim in test-fixtures/tokens.original.css)
 * after normalising only whitespace: selectors, at-rule preludes, property
 * names, values and declaration order must all match.
 */

import { readFile } from "node:fs/promises";
import { describe, expect, it } from "vitest";
import { compileLatticeStyle, LatticeStyleError } from "@coding-adventures/forme-style-lattice";
import { createTranspilerLatticeCompiler } from "@coding-adventures/forme-style-lattice/src/transpiler.ts";
import { loadSiteCss } from "./site-styles.ts";
import { document, minifyCss, sliceCss } from "./site-shell.ts";

const read = (name: string): Promise<string> => readFile(new URL(name, import.meta.url), "utf8");
const compiler = createTranspilerLatticeCompiler();

interface Rule { readonly prelude: string; readonly declarations: readonly (readonly [string, string])[]; readonly rules: readonly Rule[] }

/** Squeeze whitespace, and drop it around `:` `,` `(` `)` so `(a : b)` equals `(a: b)`. */
const squeeze = (text: string): string =>
  text.replace(/\s+/g, " ").replace(/\s*([:,()])\s*/g, "$1").trim();

/** Parse the subset of CSS the tokens use: nested blocks of declarations. */
function parseRules(css: string): Rule[] {
  const text = css.replace(/\/\*[\s\S]*?\*\//g, "");
  let i = 0;
  const block = (): Rule[] => {
    const rules: Rule[] = [];
    while (i < text.length) {
      const stop = text.slice(i).search(/[{}]/);
      if (stop === -1 || text[i + stop] === "}") break;
      const prelude = squeeze(text.slice(i, i + stop));
      i += stop + 1;
      const inner = i;
      const nested = block();
      if (nested.length > 0) {
        rules.push({ prelude, declarations: [], rules: nested });
      } else {
        const body = text.slice(inner, text.indexOf("}", inner));
        const declarations = body.split(";").map(squeeze).filter(d => d !== "").map(d => {
          const at = d.indexOf(":");
          return [d.slice(0, at), d.slice(at + 1)] as const;
        });
        i = text.indexOf("}", inner);
        rules.push({ prelude, declarations, rules: [] });
      }
      i += 1;
    }
    return rules;
  };
  return block();
}

const compileTokens = async (): Promise<string> =>
  compileLatticeStyle(compiler, { name: "tokens.lattice", text: await read("tokens.lattice") }).css;

describe("tokens.lattice", () => {
  it("compiles to the same rules as the CSS it replaced, selectors and order included", async () => {
    const compiled = parseRules(await compileTokens());
    const original = parseRules(await read("test-fixtures/tokens.original.css"));
    expect(compiled).toEqual(original);
    // Guard the guard: the comparison really covers both schemes and every token.
    expect(original.map(r => r.prelude)).toEqual([":root", "@media(prefers-color-scheme:dark)"]);
    expect(original[0]!.declarations).toHaveLength(20);
    expect(original[1]!.rules[0]!.prelude).toBe(":root");
    expect(original[1]!.rules[0]!.declarations).toHaveLength(20);
  });

  it("the parser used for the comparison notices a changed value, selector or order", () => {
    const a = parseRules(":root { --a: 1; --b: 2; }");
    expect(parseRules(":root { --a: 1; --b: 3; }")).not.toEqual(a);
    expect(parseRules(":root { --b: 2; --a: 1; }")).not.toEqual(a);
    expect(parseRules("html { --a: 1; --b: 2; }")).not.toEqual(a);
    expect(parseRules("@media (x: y) { :root { --a: 1; --b: 2; } }")).not.toEqual(parseRules("@media (x: z) { :root { --a: 1; --b: 2; } }"));
  });

  it("is deterministic", async () => {
    expect(await compileTokens()).toBe(await compileTokens());
  });

  it("products.css no longer defines the tokens, so nothing is declared twice", async () => {
    const css = (await read("products.css")).replace(/\/\*[\s\S]*?\*\//g, "");
    expect(css).not.toMatch(/:root\s*{/);
    expect(css).not.toMatch(/--bg\s*:/);
    expect(css).not.toMatch(/prefers-color-scheme/);
  });

  it("survives CSS slicing and minifying with the dark scheme intact", async () => {
    const sliced = minifyCss(sliceCss(await compileTokens(), new Set()));
    expect(sliced.startsWith(":root{--bg:#fbfaf6;")).toBe(true);
    expect(sliced).toMatch(/@media ?\(prefers-color-scheme ?: ?dark\)\{:root\{--bg:#101816;/);
    expect(sliced).toContain("--bg:#101816;");
  });

  it("keeps the syntax palette in both themes and token selectors in sliced CSS", async () => {
    const compiled = await compileTokens();
    const source = (await read("products.css")).replace(/\/\*[\s\S]*?\*\//g, "");
    const selectors = new Set(["syntax-keyword", "syntax-string", "syntax-number", "syntax-comment", "syntax-operator", "syntax-punctuation", "syntax-identifier"]);
    const sliced = minifyCss(sliceCss(`${compiled}\n${source}`, selectors));
    for (const selector of selectors) expect(sliced).toContain(`.${selector}{`);
    expect(sliced).toContain("--syntax-keyword:#7a4a00;");
    expect(sliced).toContain("--syntax-keyword:#f0c070;");
  });
});

describe("loadSiteCss", () => {
  it("puts compiled Lattice sources in front of the hand-written stylesheet", async () => {
    const files: Record<string, string> = { "a.lattice": "$c: red; a { color: $c; }", "b.lattice": "b { color: blue; }", "site.css": "p { margin: 0; }" };
    const css = await loadSiteCss({
      cssPath: "site.css",
      latticePaths: ["a.lattice", "b.lattice"],
      readText: async path => files[path]!,
      compiler,
    });
    expect(css.indexOf("color: red")).toBeLessThan(css.indexOf("color: blue"));
    expect(css.indexOf("color: blue")).toBeLessThan(css.indexOf("p { margin: 0; }"));
  });

  it("reads exactly the configured files", async () => {
    const reads: string[] = [];
    await loadSiteCss({ cssPath: "site.css", latticePaths: ["t.lattice"], readText: async p => { reads.push(p); return ""; }, compiler });
    expect(reads).toEqual(["t.lattice", "site.css"]);
  });

  it("a Lattice error fails with file, line and column and returns no stylesheet", async () => {
    const readText = async (p: string): Promise<string> => (p === "bad.lattice" ? "a {\n  color: $missing;\n}\n" : "p { x: y; }");
    await expect(loadSiteCss({ cssPath: "site.css", latticePaths: ["bad.lattice"], readText, compiler }))
      .rejects.toSatisfy((e: unknown) => e instanceof LatticeStyleError && e.file === "bad.lattice" && e.line === 2 && e.column > 0);
  });

  it("builds the real site stylesheet identically twice", async () => {
    const load = (): Promise<string> => loadSiteCss({ cssPath: "products.css", latticePaths: ["tokens.lattice"], readText: p => read(p), compiler });
    const css = await load();
    expect(css).toBe(await load());
    expect(css.startsWith(":root {")).toBe(true);
    expect(css).toContain(".site-header .shell");
  });
});

describe("pages", () => {
  it("every page inlines the tokens once, in both schemes", async () => {
    const css = await loadSiteCss({ cssPath: "products.css", latticePaths: ["tokens.lattice"], readText: p => read(p), compiler });
    const html = document({ title: "t", description: "d", canonical: "https://example.test/", css, body: "<main></main>" });
    expect(html.match(/--bg:#fbfaf6/g)).toHaveLength(1);
    expect(html.match(/--bg:#101816/g)).toHaveLength(1);
    expect(html.indexOf("--bg:#fbfaf6")).toBeLessThan(html.indexOf("--bg:#101816"));
  });
});
