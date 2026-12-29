import { describe, expect, it } from "@coding-adventures/test-bootstrap";
import { parseTokenGrammar } from "@coding-adventures/grammar-tools";

import { GrammarLexer } from "../src/grammar-lexer.js";
import type { Token } from "../src/token.js";

// The F11 wire bits are shared with the reference implementation.
const SPACE = 4;
const NEWLINE = 1;
const GAP = SPACE | NEWLINE;
const names = 'NAME = /[A-Za-z]+/\nMINUS = "-"';
const gap = (token: Token): number => (token.flags ?? 0) & GAP;
const options = { preserveTokenGaps: true };

describe("F11 trivia flags", () => {
  it("records gap bits only when requested", () => {
    const grammar = parseTokenGrammar(names);
    expect(gap(new GrammarLexer("a b", grammar).tokenize()[1])).toBe(0);
    expect(gap(new GrammarLexer("a b", grammar, options).tokenize()[1])).toBe(SPACE);
  });

  it("keeps adjacent, space-separated and newline-separated tokens distinct", () => {
    const tokens = new GrammarLexer("a-b c\n d", parseTokenGrammar(names), options).tokenize();
    expect(tokens.map((token) => [token.type, gap(token)])).toEqual([
      ["NAME", 0], ["MINUS", 0], ["NAME", 0], ["NAME", SPACE],
      ["NEWLINE", 0], ["NAME", GAP], ["EOF", 0],
    ]);
  });

  it("counts skipped comment line breaks and treats a newline inside a token as token text", () => {
    const grammar = parseTokenGrammar(
      'TEXT = /"[^"]*"/\n' + names + "\nskip:\n  COMMENT = /\\/\\*[^*]*\\*\\//",
    );
    const tokens = new GrammarLexer('a/*\n*/b"x\ny"c', grammar, options).tokenize();
    expect(tokens.filter((token) => token.type !== "EOF").map(gap)).toEqual([0, GAP, 0, 0]);
  });

  it("carries the line gap across structural indentation tokens", () => {
    const grammar = parseTokenGrammar("mode: indentation\n" + names + "\nskip:\n  SPACE = /[ ]+/");
    const tokens = new GrammarLexer("a\n  b c\nlast\n", grammar, options)
      .tokenize();
    expect(tokens.filter((token) => token.type === "NAME").map(gap)).toEqual([0, GAP, SPACE, GAP]);
    expect(tokens.filter((token) => token.type !== "NAME").map(gap)).toEqual(
      tokens.filter((token) => token.type !== "NAME").map(() => 0),
    );
  });

  it("gives replacements the suppressed token's gap and tracks a fully suppressed token as trivia", () => {
    const lexer = new GrammarLexer("a -b-c", parseTokenGrammar(names), options);
    let seen = 0;
    lexer.setOnToken((token, context) => {
      if (token.type !== "MINUS") return;
      context.suppress();
      if (seen++ === 0) context.emit({ ...token, type: "SEPARATOR", flags: 0 });
    });
    expect(lexer.tokenize().map((token) => [token.type, gap(token)])).toEqual([
      ["NAME", 0], ["SEPARATOR", SPACE], ["NAME", 0], ["NAME", SPACE], ["EOF", 0],
    ]);
  });

  it("restores pending gaps when the next token is read again", () => {
    const lexer = new GrammarLexer("a\n b", parseTokenGrammar(names), options);
    lexer.nextToken();
    expect(lexer.nextToken().type).toBe("NEWLINE");
    const boundary = lexer.snapshot();
    const token = lexer.nextToken();
    expect(gap(token)).toBe(GAP);
    lexer.nextToken();
    lexer.restore(boundary);
    expect(lexer.nextToken()).toEqual(token);
  });
});
