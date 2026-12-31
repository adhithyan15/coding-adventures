import { afterEach, describe, expect, it, vi } from "vitest";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { loadBookFonts } from "../src/loader.js";
import { scriptWrappers, measureGlyphCoverage } from "../src/glyph-coverage.js";
import { loadMainFontCharset } from "../src/loader.js";
import * as declarations from "../src/font-declarations.js";

const roots: string[] = [];
afterEach(() => { vi.restoreAllMocks(); for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true }); });
function throughLoader(preamble: string) {
  const root = mkdtempSync(join(tmpdir(), "hl-font-declarations-"));
  roots.push(root);
  mkdirSync(join(root, "test/book"), { recursive: true });
  writeFileSync(join(root, "test/book/preamble.tex"), preamble);
  return loadBookFonts(root);
}

describe("bounded font declarations (#20430)", () => {
  for (const [name, malformed] of [
    ["unterminated options", "\\newfontfamily\\a[".repeat(1_000)],
    ["unterminated names", "\\newfontfamily\\a{".repeat(1_000)],
    ["heads sharing one closing option", "\\newfontfamily\\a[".repeat(1_000) + "]{A.ttf}"],
  ]) {
    it(`refuses ${name} through both production callers`, () => {
      expect(() => scriptWrappers(malformed!)).toThrow(/font declaration/);
      expect(() => throughLoader(malformed!)).toThrow(/font declaration/);
    });
  }
});


describe("static declaration grammar and work bound", () => {
  it("handles grouped options, comments, escaped symbols and static names", () => {
    const source = String.raw`% \newfontfamily\commented{Ignored.ttf}
\\newfontfamily\escaped{Ignored.ttf}
\% \newfontfamily % declaration comment
\af[RawFeature={a]b}, % option comment
 Path=fonts/]{ A.ttf }
\newfontfamily\bf{B.otf}`;
    expect(declarations.scanFontDeclarations(source)).toEqual([
      { family: "af", file: "A.ttf" }, { family: "bf", file: "B.otf" },
    ]);
  });

  it.each([
    String.raw`\newfontfamily`, String.raw`\newfontfamily{\a}{A.ttf}`,
    String.raw`\newfontfamily\%{A.ttf}`, String.raw`\newfontfamily\a[]{}`,
    String.raw`\newfontfamily\a[}]{A.ttf}`, String.raw`\newfontfamily\a[]{A{B}.ttf}`,
    String.raw`\newfontfamily\a[]{A\b.ttf}`, String.raw`\newfontfamily\a[]{A% comment`,
    String.raw`\newfontfamily\a[foo`, String.raw`\newfontfamily\a[]{A.ttf`,
    String.raw`\newfontfamily\a`,
  ])("refuses unsupported or incomplete declaration %s", (source) => {
    expect(() => declarations.scanFontDeclarations(source)).toThrow(/font declaration at offset/);
  });

  it("bounds actual inspections through both production callers", () => {
    const original = declarations.scanFontDeclarations;
    let inspections = 0;
    let previous: number | bigint = -1;
    let firstInvalidOffset: { previous: number | bigint; offset: number | bigint | string } | undefined;
    vi.spyOn(declarations, "scanFontDeclarations").mockImplementation((source) => original(source, (offset) => {
      // The numeric matcher accepts numbers and bigints. Record its first
      // failure without creating an assertion for every inspected character.
      if (firstInvalidOffset === undefined) {
        const numeric = typeof offset === "number" || typeof offset === "bigint";
        if (!numeric || !(offset >= previous)) {
          firstInvalidOffset = { previous, offset: numeric ? offset : typeof offset };
        } else {
          previous = offset;
        }
      }
      inspections += 1;
    }));
    for (const size of [1_000, 2_000, 4_000, 8_000]) {
      const inputs = [
        { source: "\\newfontfamily\\a[".repeat(size), malformed: true },
        { source: "\\newfontfamily\\a{".repeat(size), malformed: true },
        { source: "\\newfontfamily\\a[".repeat(size) + "]{A.ttf}", malformed: true },
        { source: "\\newfontfamily\\a" + " ".repeat(size * 8) + "{A.ttf}", malformed: false },
        { source: ("\\newfontfamily\\a{A.ttf}\n").repeat(size), malformed: false },
      ];
      for (const input of inputs) for (const caller of [scriptWrappers, throughLoader]) {
        inspections = 0;
        previous = -1;
        firstInvalidOffset = undefined;
        if (input.malformed) expect(() => caller(input.source)).toThrow(/font declaration/);
        else expect(() => caller(input.source)).not.toThrow();
        expect(firstInvalidOffset).toBeUndefined();
        expect(inspections).toBeGreaterThan(0);
        expect(inspections).toBeLessThanOrEqual(input.source.length * 12);
      }
    }
  });

  it("preserves every real book font/wrapper inventory and measured glyph result", () => {
    const expected = JSON.parse(readFileSync(new URL("./fixtures/font-declaration-inventory.json", import.meta.url), "utf8"));
    const books = loadBookFonts();
    expect(books.map((book) => ({ language: book.language, fonts: Object.keys(book.scriptFonts).sort(),
      wrappers: [...scriptWrappers(book.preamble)] }))).toEqual(expected.inventory);
    const glyphs = measureGlyphCoverage(books, loadMainFontCharset());
    expect(glyphs.gaps).toEqual([]);
    expect(glyphs.unmeasuredFonts).toEqual([]);
    expect(glyphs.summary.unmeasuredFontUses).toBe(0);
  }, 60_000);
});
