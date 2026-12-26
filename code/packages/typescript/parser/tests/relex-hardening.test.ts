/**
 * Tests for the #22384 hardening of the lazy (F12) parse, the TypeScript twin
 * of Go's #22360 and Python's #22366:
 *
 * - a grammar built in code is held to the `relex:` section's caps;
 * - a lexer that is not fresh, or that another parser claimed, is refused;
 * - a lexer moved behind the parser's back fails the parse.
 *
 * (The relex tables and the reading cache were already hashed here.)
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";

import {
  MAX_RELEX_FROM,
  MAX_RELEX_PAIRS,
  MAX_RELEX_RULES,
  parseParserGrammar,
  parseTokenGrammar,
  type ParserGrammar,
  type RelexRule,
} from "@coding-adventures/grammar-tools";
import { GrammarLexer, type LexerSnapshot } from "@coding-adventures/lexer";

import {
  GrammarParser,
  GrammarParseError,
  LexerInUseError,
  LexerMovedError,
  LexerTokenSource,
  collectTokens,
  type ResumableLexer,
} from "../src/index.js";
import { RELEX_MAX_FROM, RELEX_MAX_PAIRS, RELEX_MAX_RULES } from "../src/grammar-parser.js";

const TOKENS = parseTokenGrammar([
  "NAME = /[a-z]+/",
  "REGEX = /\\/[^\\/\\n]+\\//",
  "SLASH = /\\//",
  "RPAREN = /\\)/",
  "SEMI = /;/",
  "skip:",
  "  WS = /[ \\t]+/",
  "group div:",
  "  SLASH = /\\//",
].join("\n"));

const RULES = [
  "program = { stmt } ;",
  "stmt = expr SEMI ;",
  "expr = term { SLASH term } ;",
  "term = NAME | REGEX ;",
].join("\n");

const GRAMMAR = parseParserGrammar(`relex:\n  SLASH from REGEX in mode div\n${RULES}`);

const lexerFor = (source: string): GrammarLexer => new GrammarLexer(source, TOKENS);

function withRelex(relex: RelexRule[]): ParserGrammar {
  return { ...parseParserGrammar(RULES), relex };
}

function rules(count: number, sources: number): RelexRule[] {
  const from = Array.from({ length: sources }, (_, i) => `T${i}`);
  return Array.from({ length: count }, (_, i) => ({ target: `X${i}`, from, mode: "m", lineNumber: i + 1 }));
}

describe("hand-built grammars are held to the relex caps", () => {
  it("uses grammar-tools' caps (repeated, not imported, at runtime)", () => {
    expect([RELEX_MAX_RULES, RELEX_MAX_FROM, RELEX_MAX_PAIRS])
      .toEqual([MAX_RELEX_RULES, MAX_RELEX_FROM, MAX_RELEX_PAIRS]);
  });

  it("accepts a grammar at the pair cap", () => {
    const g = withRelex(rules(MAX_RELEX_PAIRS / MAX_RELEX_FROM, MAX_RELEX_FROM));
    expect(() => GrammarParser.withLexer(lexerFor("a;"), g)).not.toThrow();
  });

  it("refuses one pair over the cap, too many sources and too many rules", () => {
    const over = [
      ...rules(MAX_RELEX_PAIRS / MAX_RELEX_FROM, MAX_RELEX_FROM),
      { target: "Z", from: ["T0"], mode: "m", lineNumber: 99 },
    ];
    for (const [relex, message] of [
      [over, "Too many relex (target, from) pairs: 4097 (max 4096)"],
      [rules(1, MAX_RELEX_FROM + 1), "has 65 sources (max 64)"],
      [rules(MAX_RELEX_RULES + 1, 0), "Too many relex rules: 4097 (max 4096)"],
    ] as const) {
      const lexer = lexerFor("a;");
      expect(() => GrammarParser.withLexer(lexer, withRelex([...relex]))).toThrow(GrammarParseError);
      expect(() => GrammarParser.withLexer(lexerFor("a;"), withRelex([...relex]))).toThrow(message);
      // Refused before the lexer is touched: it is still free to claim.
      expect(lexer.claim()).toBe(true);
    }
  });
});

describe("one fresh lexer per parser", () => {
  it("refuses a lexer reused after a failed parse (the Python repro)", () => {
    const lexer = lexerFor("a ) b; c;");
    expect(() => GrammarParser.withLexer(lexer, GRAMMAR).parse()).toThrow(GrammarParseError);
    expect(() => GrammarParser.withLexer(lexer, GRAMMAR)).toThrow(LexerInUseError);
  });

  it("refuses a lexer that is not at the start, leaving it unclaimed", () => {
    const lexer = lexerFor("a; b;");
    lexer.nextToken();
    expect(() => GrammarParser.withLexer(lexer, GRAMMAR)).toThrow("(offset 1)");
    expect(lexer.claim()).toBe(true);
  });

  it("refuses a lexer another parser claimed; the first still parses", () => {
    const lexer = lexerFor("a; b;");
    const first = GrammarParser.withLexer(lexer, GRAMMAR);
    expect(() => GrammarParser.withLexer(lexer, GRAMMAR)).toThrow("another parser claimed it");
    expect(collectTokens(first.parse()).map((t) => t.value)).toEqual(["a", ";", "b", ";"]);
  });

  it("refuses a lexer whose claim does not answer true", () => {
    const lexer = lexerFor("a;");
    const sly: ResumableLexer<LexerSnapshot> = {
      snapshot: () => lexer.snapshot(),
      restore: (s) => lexer.restore(s),
      nextToken: (m) => lexer.nextToken(m),
      offset: () => lexer.offset(),
      claim: () => "yes" as unknown as boolean,
    };
    expect(() => new LexerTokenSource(sly, [])).toThrow(LexerInUseError);
  });
});

/** A GrammarLexer that moves itself one token on at its `skipAt`-th snapshot. */
function sneaky(source: string, skipAt: number): ResumableLexer<LexerSnapshot> {
  const lexer = lexerFor(source);
  let snaps = 0;
  return {
    snapshot: () => {
      snaps += 1;
      if (snaps === skipAt) lexer.nextToken();
      return lexer.snapshot();
    },
    restore: (s) => lexer.restore(s),
    nextToken: (m) => lexer.nextToken(m),
    offset: () => lexer.offset(),
    claim: () => lexer.claim(),
  };
}

describe("a lexer moved behind the parser's back fails the parse", () => {
  it("between withLexer and parse", () => {
    const lexer = lexerFor("a; b;");
    const parser = GrammarParser.withLexer(lexer, GRAMMAR);
    lexer.nextToken();
    expect(() => parser.parse()).toThrow(LexerMovedError);
  });

  it("at each of the first six snapshots of a parse", () => {
    for (let skipAt = 1; skipAt <= 6; skipAt++) {
      expect(() => GrammarParser.withLexer(sneaky("a; b / c; d;", skipAt), GRAMMAR).parse())
        .toThrow(/something else moved it/);
    }
  });

  it("control: an honest lexer parses", () => {
    const ast = GrammarParser.withLexer(sneaky("a; b / c; d;", -1), GRAMMAR).parse();
    expect(collectTokens(ast).map((t) => t.type)).toEqual([
      "NAME", "SEMI", "NAME", "SLASH", "NAME", "SEMI", "NAME", "SEMI",
    ]);
  });

  it("before a peek saves the state to come back to", () => {
    const lexer = lexerFor("/b/ c");
    const s = new LexerTokenSource(lexer, ["REGEX"]);
    s.tokenAt(0);
    lexer.nextToken();
    expect(() => s.peekAt(0, "div")).toThrow(LexerMovedError);
  });
});

describe("a token source that threw is unusable (security review, round 1)", () => {
  it("a failed peek does not leave a duplicated stream behind", () => {
    // The reviewer's repro: peeking in an unknown mode threw before the
    // lexer moved, the lexer was left before token 1, and the next tokens
    // repeated /b/. Now the lexer is put back, and the source refuses to go
    // on after the error anyway.
    const lexer = lexerFor("a /b/ c;");
    const s = new LexerTokenSource(lexer, ["REGEX"]);
    s.tokenAt(1);
    const at = lexer.offset();
    let first: unknown = null;
    try {
      s.peekAt(1, "bogus");
    } catch (error) {
      first = error;
    }
    expect(first).toBeInstanceOf(Error);
    expect(lexer.offset()).toBe(at); // put back where filling left it
    expect(() => s.tokenAt(5)).toThrow((first as Error).message);
    expect(() => s.peekAt(1, "div")).toThrow((first as Error).message);
    expect(() => s.relexAt(1, "div")).toThrow((first as Error).message);
  });

  it("control: a good peek leaves the stream as it was", () => {
    const s = new LexerTokenSource(lexerFor("a /b/ c;"), ["REGEX"]);
    s.tokenAt(1);
    expect(s.peekAt(1, "div").type).toBe("SLASH");
    expect([2, 3, 4].map((i) => s.tokenAt(i).type)).toEqual(["NAME", "SEMI", "EOF"]);
  });
});

describe("every way of building a parser is held to the same rules", () => {
  it("refuses a token source that already drives a parser", () => {
    const source = new LexerTokenSource(lexerFor("a;"), ["REGEX"]);
    const first = new GrammarParser([], GRAMMAR, { _source: source });
    expect(() => new GrammarParser([], GRAMMAR, { _source: source })).toThrow("already drives a parser");
    expect(collectTokens(first.parse()).map((t) => t.value)).toEqual(["a", ";"]);
  });

  it("holds the constructor to the relex caps, with or without a source", () => {
    const over = withRelex(rules(1, MAX_RELEX_FROM + 1));
    expect(() => new GrammarParser([], over)).toThrow("has 65 sources (max 64)");
    const source = new LexerTokenSource(lexerFor("a;"), []);
    expect(() => new GrammarParser([], over, { _source: source })).toThrow("has 65 sources (max 64)");
  });
});
