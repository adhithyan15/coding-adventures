import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { createLispLexer, tokenizeLisp } from "../src/index.js";

describe("Lisp lexer", () => {
  it("tokenizes a basic definition", () => {
    const tokens = tokenizeLisp("(define x 42)");
    expect(tokens.map((token) => token.type)).toEqual([
      "LPAREN",
      "SYMBOL",
      "SYMBOL",
      "NUMBER",
      "RPAREN",
      "EOF",
    ]);
    expect(tokens.map((token) => token.value)).toEqual([
      "(",
      "define",
      "x",
      "42",
      ")",
      "",
    ]);
  });

  it("keeps operator names as symbols", () => {
    const tokens = tokenizeLisp("(+ -42 (* x 2))");
    expect(tokens[1].type).toBe("SYMBOL");
    expect(tokens[1].value).toBe("+");
    expect(tokens[2].type).toBe("NUMBER");
    expect(tokens[2].value).toBe("-42");
    expect(tokens[4].type).toBe("SYMBOL");
    expect(tokens[4].value).toBe("*");
  });

  it("skips comments and tokenizes dotted pairs and quotes", () => {
    const tokens = tokenizeLisp("; ignore me\n'(a . b)");
    const types = tokens.map((token) => token.type);
    expect(types).toEqual([
      "QUOTE",
      "LPAREN",
      "SYMBOL",
      "DOT",
      "SYMBOL",
      "RPAREN",
      "EOF",
    ]);
  });

  it("creates a configurable lexer instance", () => {
    const lexer = createLispLexer('"hello\\nworld"');
    const tokens = lexer.tokenize();
    expect(tokens[0].type).toBe("STRING");
    expect(tokens[0].value).toBe("hello\\nworld");
  });
});
