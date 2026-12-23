/**
 * Tests for the F12 `relex:` section of .grammar files.
 *
 * A relex rule says: when the grammar expects TARGET and the lexer's first
 * guess produced one of FROM, lex that token again in MODE. grammar-tools
 * parses the section, validates it against the .tokens file, and emits it
 * into the generated `_grammar.ts`. Grammars without the section are
 * unchanged, byte for byte.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";

import {
  compileParserGrammar,
  crossValidate,
  MAX_RELEX_FROM,
  MAX_RELEX_PAIRS,
  MAX_RELEX_RULES,
  parseParserGrammar,
  parseTokenGrammar,
  ParserGrammarError,
  validateParserGrammar,
} from "../src/index.js";

const RULES = [
  "program = { expr } ;",
  "expr = NAME { SLASH NAME } | REGEX ;",
].join("\n");

const TOKENS = [
  "NAME = /[a-z]+/",
  "REGEX = /\\/[^\\/]+\\//",
  "SLASH = /\\//",
  "group div:",
  "  SLASH = /\\//",
].join("\n");

describe("parsing the relex: section", () => {
  it("reads target, sources and mode, keeping line numbers", () => {
    const grammar = parseParserGrammar([
      "relex:",
      "  SLASH from REGEX in mode div   # after a NAME",
      "",
      "  # a comment line",
      "  REGEX from SLASH | SLASH_EQUALS in mode default",
      RULES,
    ].join("\n"));
    expect(grammar.relex).toEqual([
      { target: "SLASH", from: ["REGEX"], mode: "div", lineNumber: 2 },
      { target: "REGEX", from: ["SLASH", "SLASH_EQUALS"], mode: "default", lineNumber: 5 },
    ]);
    expect(grammar.rules.map((r) => [r.name, r.lineNumber])).toEqual([
      ["program", 6],
      ["expr", 7],
    ]);
  });

  it("ends the section at the first rule in column 0, wherever it sits", () => {
    const grammar = parseParserGrammar([
      "program = { expr } ;",
      "relex:",
      "  SLASH from REGEX in mode div",
      "expr = NAME",
      "     | REGEX ;",
    ].join("\n"));
    expect(grammar.relex).toHaveLength(1);
    expect(grammar.rules.map((r) => r.name)).toEqual(["program", "expr"]);
  });

  it("leaves grammars without the section exactly as before", () => {
    const grammar = parseParserGrammar(RULES);
    expect("relex" in grammar).toBe(false);
  });

  it("accepts an empty section", () => {
    expect(parseParserGrammar(`relex:\n${RULES}`).relex).toEqual([]);
  });

  it("does not treat an indented or suffixed 'relex:' as a section", () => {
    expect(() => parseParserGrammar(`  relex:\n${RULES}`)).toThrow(ParserGrammarError);
  });

  const malformed: Array<[string, RegExp]> = [
    ["  SLASH REGEX in mode div", /no 'from'/],
    ["  SLASH from REGEX", /no 'in mode MODE'/],
    ["  SLASH from REGEX in div", /no 'in mode MODE'/],
    ["  SLASH from REGEX in mode div extra", /no 'in mode MODE'/],
    ["  slash from REGEX in mode div", /not a terminal name/],
    ["  SLASH from regex in mode div", /not a terminal name/],
    ["  SLASH from REGEX in mode 9div", /not a mode name/],
    ["  SLASH from REGEX NAME in mode div", /separated by '\|'/],
    ["  SLASH from REGEX | in mode div", /cannot end with '\|'/],
    ["  SLASH from REGEX | REGEX in mode div", /listed twice/],
    ["  SLASH from SLASH | REGEX in mode div", /re-read as itself/],
    ["  SLASH from in mode div", /no 'in mode MODE'/],
    ["  LEX_ERROR from REGEX in mode div", /'LEX_ERROR' cannot take part/],
    ["  SLASH from EOF in mode div", /'EOF' cannot take part/],
  ];
  for (const [line, why] of malformed) {
    it(`rejects ${JSON.stringify(line.trim())}`, () => {
      let error: unknown;
      try {
        parseParserGrammar(`relex:\n${line}\n${RULES}`);
      } catch (e) {
        error = e;
      }
      expect(error).toBeInstanceOf(ParserGrammarError);
      expect((error as ParserGrammarError).message).toMatch(why);
      expect((error as ParserGrammarError).lineNumber).toBe(2);
    });
  }

  it("rejects a second section", () => {
    expect(() => parseParserGrammar(
      ["relex:", "  SLASH from REGEX in mode div", "relex:", RULES].join("\n"),
    )).toThrow(/Duplicate 'relex:' section/);
    expect(() => parseParserGrammar(
      ["relex:", "program = NAME ;", "relex:"].join("\n"),
    )).toThrow(/Duplicate 'relex:' section/);
  });

  it("rejects two rules for the same expected and found pair", () => {
    // The mode to use would depend on rule order: refuse instead.
    expect(() => parseParserGrammar([
      "relex:",
      "  SLASH from REGEX in mode div",
      "  SLASH from NAME | REGEX in mode other",
      RULES,
    ].join("\n"))).toThrow(/SLASH from REGEX already declared on line 2/);
  });

  it("enforces the caps", () => {
    const tooManySources = Array.from({ length: MAX_RELEX_FROM + 1 }, (_, i) => `T${i}`).join(" | ");
    expect(() => parseParserGrammar(`relex:\n  X from ${tooManySources} in mode m\n${RULES}`))
      .toThrow(new RegExp(`more than ${MAX_RELEX_FROM} sources`));

    const lines = Array.from({ length: MAX_RELEX_RULES + 1 }, (_, i) => `  X${i} from Y in mode m`);
    expect(() => parseParserGrammar(`relex:\n${lines.join("\n")}\n${RULES}`))
      .toThrow(new RegExp(`Too many relex rules \\(max ${MAX_RELEX_RULES}\\)`));

    expect(() => parseParserGrammar(`relex:\n  X from ${"Y".repeat(5000)} in mode m\n${RULES}`))
      .toThrow(/longer than 4096 characters/);
  });

  it("caps the (target, from) pairs of a section at MAX_RELEX_PAIRS", () => {
    // 64 rules of 64 sources is exactly the cap; one more pair is over it.
    const sources = Array.from({ length: MAX_RELEX_FROM }, (_, i) => `T${i}`).join(" | ");
    const atCap = Array.from(
      { length: MAX_RELEX_PAIRS / MAX_RELEX_FROM },
      (_, i) => `  X${i} from ${sources} in mode m`,
    );
    expect(parseParserGrammar(`relex:\n${atCap.join("\n")}\n${RULES}`).relex).toHaveLength(
      MAX_RELEX_PAIRS / MAX_RELEX_FROM,
    );
    const over = [...atCap, "  Z from T0 in mode m"];
    expect(() => parseParserGrammar(`relex:\n${over.join("\n")}\n${RULES}`))
      .toThrow(`Line ${MAX_RELEX_PAIRS / MAX_RELEX_FROM + 2}: Too many relex (target, from) pairs (max 4096)`);
  });
});

describe("validating relex rules", () => {
  it("reports undefined tokens against a token name set", () => {
    const grammar = parseParserGrammar(`relex:\n  SLASH from REGEX | NOPE in mode div\n${RULES}`);
    expect(validateParserGrammar(grammar, new Set(["NAME", "REGEX", "SLASH"])))
      .toEqual(["Line 2: Relex rule names undefined token 'NOPE'"]);
    // Without a token set there is nothing to check against.
    expect(validateParserGrammar(grammar)).toEqual([]);
  });

  it("cross-validates tokens and modes against the .tokens file", () => {
    const tokens = parseTokenGrammar(TOKENS);
    const good = parseParserGrammar(
      `relex:\n  SLASH from REGEX in mode div\n  REGEX from SLASH in mode default\n${RULES}`,
    );
    expect(crossValidate(tokens, good).filter((i) => i.startsWith("Error"))).toEqual([]);

    const bad = parseParserGrammar(`relex:\n  SLASH from MISSING in mode nowhere\n${RULES}`);
    expect(crossValidate(tokens, bad).filter((i) => i.startsWith("Error"))).toEqual([
      "Error: Relex rule (line 2) names token 'MISSING' which is not defined in the tokens file",
      "Error: Relex rule (line 2) names lexer mode 'nowhere' which is not a group in the tokens file",
    ]);
  });

  it("does not accept inherited object keys as modes", () => {
    const tokens = parseTokenGrammar(TOKENS);
    const grammar = parseParserGrammar(`relex:\n  SLASH from REGEX in mode toString\n${RULES}`);
    expect(crossValidate(tokens, grammar).some((i) => i.includes("'toString'"))).toBe(true);
  });
});

describe("compiling relex rules", () => {
  it("emits the rules into the generated grammar", () => {
    const grammar = parseParserGrammar(`relex:\n  SLASH from REGEX | NAME in mode div\n${RULES}`);
    const out = compileParserGrammar(grammar, "toy.grammar");
    expect(out).toContain(
      '  relex: [\n    { target: "SLASH", from: ["REGEX", "NAME"], mode: "div", lineNumber: 2 },\n  ],',
    );
  });

  it("emits an empty list for an empty section", () => {
    const out = compileParserGrammar(parseParserGrammar(`relex:\n${RULES}`));
    expect(out).toContain("  relex: [],");
  });

  it("emits nothing new for grammars without the section", () => {
    const out = compileParserGrammar(parseParserGrammar(RULES));
    expect(out).not.toContain("relex");
  });

  it("round-trips: the generated module evaluates to the parsed grammar", async () => {
    const grammar = parseParserGrammar(`relex:\n  SLASH from REGEX in mode div\n${RULES}`);
    const source = compileParserGrammar(grammar)
      .replace(/^import type .*$/m, "")
      .replace("export const PARSER_GRAMMAR: ParserGrammar =", "return");
    const evaluated = new Function(source)();
    expect(evaluated).toEqual(grammar);
  });
});
