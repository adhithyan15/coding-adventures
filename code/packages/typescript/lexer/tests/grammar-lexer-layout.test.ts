import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { parseTokenGrammar } from "@coding-adventures/grammar-tools";
import { GrammarLexer, grammarTokenize } from "../src/index.js";

const grammar = parseTokenGrammar([
  "mode: layout",
  "NAME = /[A-Za-z]+/",
  'LPAREN = "("',
  'RPAREN = ")"',
  'LBRACE = "{"',
  'RBRACE = "}"',
  "skip:",
  "  WS = /[ \\t]+/",
  "layout_keywords:",
  "  do",
].join("\n"));

describe("layout through the public grammar lexer", () => {
  it("anchors nested virtual braces and separators to the following source tokens", () => {
    const tokens = grammarTokenize("do\n\n  alpha\n  do\n    beta\n  gamma\noutside", grammar, {
      preserveSourceInfo: true,
    });
    expect(tokens.filter(({ type }) => type.startsWith("VIRTUAL_"))
      .map(({ type, line, column, startOffset }) => [type, line, column, startOffset])).toEqual([
      ["VIRTUAL_LBRACE", 3, 3, 6],
      ["VIRTUAL_SEMICOLON", 4, 3, 14],
      ["VIRTUAL_LBRACE", 5, 5, 21],
      ["VIRTUAL_RBRACE", 6, 3, 28],
      ["VIRTUAL_SEMICOLON", 6, 3, 28],
      ["VIRTUAL_RBRACE", 7, 1, 34],
    ]);
    expect(tokens.at(-1)?.type).toBe("EOF");
  });

  it("lets explicit braces delimit the block without virtual tokens", () => {
    const tokens = grammarTokenize("do {\n alpha\n beta\n}", grammar);
    expect(tokens.map(({ type }) => type)).toEqual([
      "NAME", "LBRACE", "NEWLINE", "NAME", "NEWLINE", "NAME", "NEWLINE", "RBRACE", "EOF",
    ]);
  });

  it("suppresses separators inside parentheses and closes the implicit block at EOF", () => {
    const tokens = grammarTokenize("do\n  alpha(\n  beta)\n  gamma", grammar);
    expect(tokens.map(({ type }) => type)).toEqual([
      "NAME", "NEWLINE", "VIRTUAL_LBRACE", "NAME", "LPAREN", "NEWLINE", "NAME", "RPAREN",
      "NEWLINE", "VIRTUAL_SEMICOLON", "NAME", "VIRTUAL_RBRACE", "EOF",
    ]);
    expect(tokens.at(-2)?.column).toBe(tokens.at(-1)?.column);
  });
});

describe("public grammar lexer setup", () => {
  it("validates the token budget at construction", () => {
    for (const maxTokens of [0, -1, 1.5]) {
      expect(() => new GrammarLexer("do item", grammar, { maxTokens })).toThrow("positive safe integer");
    }
  });

  it("applies pre- and post-token hooks around case-folded layout matching", () => {
    const lexer = new GrammarLexer("begin item", grammar);
    lexer.addPreTokenize((source) => source.replace("begin", "DO"));
    lexer.addPostTokenize((tokens) => tokens.map((token) => token.value === "item" ? { ...token, value: "ITEM" } : token));
    expect(lexer.tokenize().map(({ type, value }) => [type, value])).toEqual([
      ["NAME", "DO"], ["VIRTUAL_LBRACE", "{"], ["NAME", "ITEM"], ["VIRTUAL_RBRACE", "}"], ["EOF", ""],
    ]);
  });
});
