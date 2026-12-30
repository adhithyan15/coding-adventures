import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { parseParserGrammar, parseTokenGrammar } from "@coding-adventures/grammar-tools";
import { GrammarLexer, TOKEN_PRECEDED_BY_SPACE } from "@coding-adventures/lexer";

import { collectTokens, GrammarParser } from "../src/index.js";

const tokens = parseTokenGrammar('NAME = /[a-z]+/\nNUMBER = /[0-9]+/\nDOT = "."\nMINUS = "-"');

function parse(source: string, grammar: string, lazy = false) {
  const lexer = new GrammarLexer(source, tokens, { preserveSourceInfo: true, preserveTokenGaps: true });
  const rules = parseParserGrammar(grammar);
  return lazy ? GrammarParser.withLexer(lexer, rules).parse() : new GrammarParser(lexer.tokenize(), rules).parse();
}

describe("F11 token-adjacency parser", () => {
  it("uses the gap after a quantifier dot and leaves the tree and token ranges intact", () => {
    const grammar = "program = NAME @space_after_next DOT NAME ;";
    const baseline = parse("a. b", "program = NAME DOT NAME ;");
    expect(parse("a. b", grammar)).toEqual(baseline);
    expect(parse("a. b", grammar, true)).toEqual(baseline);
    expect(() => parse("a.b", grammar)).toThrow();
    expect(() => parse("a.b", grammar, true)).toThrow();
  });

  it("discriminates an attached argument from subtraction under negative lookahead", () => {
    const grammar = [
      "program = command | subtraction ;",
      "command = NAME @space_before !@space_after_next MINUS NUMBER ;",
      "subtraction = NAME MINUS NUMBER ;",
    ].join("\n");
    expect(parse("f -1", grammar).children[0]).toHaveProperty("ruleName", "command");
    expect(parse("f - 1", grammar).children[0]).toHaveProperty("ruleName", "subtraction");
    expect(parse("f-1", grammar).children[0]).toHaveProperty("ruleName", "subtraction");
  });

  it("counts a skipped NEWLINE at either inspected position", () => {
    const grammar = "program = NAME @newline_before @space_after_next DOT NAME ;";
    expect(collectTokens(parse("a\n.\nb", grammar)).map((token) => token.value)).toEqual(["a", ".", "b"]);
    expect(() => parse("a\n.\nb", "program = NAME NEWLINE @space_after_next DOT NAME ;")).toThrow();
    expect(() => parse("a.\nb", grammar)).toThrow();
  });

  it("checks the negative gap forms on either side of the next token", () => {
    const grammar = "program = NAME &@no_space_before @no_space_after_next DOT @no_newline_before NAME ;";
    expect(collectTokens(parse("a.b", grammar)).map((token) => token.value)).toEqual(["a", ".", "b"]);
    for (const source of ["a .b", "a. b", "a.\nb"]) {
      expect(() => parse(source, grammar)).toThrow();
    }
  });

  it("terminates an unvalidated zero-width repetition without adding AST children", () => {
    for (const repeated of ["{ @space_before }", "{ @space_before }+", "{ @space_before // @no_newline_before }"]) {
      expect(collectTokens(parse("a b", "program = NAME " + repeated + " NAME ;"))
        .map((token) => token.value)).toEqual(["a", "b"]);
    }
  });

  it("uses the terminal token when a custom token array supplies EOF gap flags", () => {
    const input = [
      { type: "NAME", value: "a", line: 1, column: 1 },
      { type: "EOF", value: "", line: 1, column: 3, flags: TOKEN_PRECEDED_BY_SPACE },
    ];
    const grammar = parseParserGrammar("program = NAME @space_after_next ;");
    expect(collectTokens(new GrammarParser(input, grammar).parse()).map((token) => token.value)).toEqual(["a"]);
  });
});
