/**
 * Tests for F12 parser-driven lexical goals in GrammarParser.
 *
 * The toy language has the classic ambiguity: `/` may start a regular
 * expression or be division. The toy lexer has no F10 transitions, so its
 * first guess is always "regular expression" where one fits; the grammar's
 * `relex:` rules correct it. Each property is tested with a negative
 * control: the same input without the rule, or without the lazy source,
 * fails.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { readdirSync, readFileSync } from "fs";
import { dirname, join } from "path";
import { fileURLToPath } from "url";

import { parseParserGrammar, parseTokenGrammar, type ParserGrammar } from "@coding-adventures/grammar-tools";
import { GrammarLexer, LEX_ERROR, type Token } from "@coding-adventures/lexer";

import {
  GrammarParser,
  GrammarParseError,
  LexerTokenSource,
  RELEX_CAP_BASE,
  RELEX_CAP_FACTOR,
  RELEX_WORK_BASE,
  RELEX_WORK_FACTOR,
  collectTokens,
  type ASTNode,
  type ResumableLexer,
} from "../src/index.js";

const GRAMMARS = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..", "..", "grammars");

const TOKENS = parseTokenGrammar([
  "NAME = /[a-z]+/",
  "NUMBER = /[0-9]+/",
  "REGEX = /\\/[^\\/\\n]+\\//",
  "SLASH = /\\//",
  "LPAREN = /\\(/",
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
  "term = NAME | NUMBER | REGEX | LPAREN expr RPAREN ;",
].join("\n");

const WITH_RELEX = parseParserGrammar(`relex:\n  SLASH from REGEX in mode div\n${RULES}`);
const WITHOUT_RELEX = parseParserGrammar(RULES);

function parseLazily(source: string, grammar: ParserGrammar = WITH_RELEX): ASTNode {
  return GrammarParser.withLexer(new GrammarLexer(source, TOKENS), grammar).parse();
}

function leaves(ast: ASTNode): string[] {
  return collectTokens(ast).map((t) => `${t.type}:${t.value}`);
}

describe("relex on mismatch", () => {
  it("re-reads a regex guess as division where the grammar needs SLASH", () => {
    expect(leaves(parseLazily("a / b / c;"))).toEqual([
      "NAME:a", "SLASH:/", "NAME:b", "SLASH:/", "NAME:c", "SEMI:;",
    ]);
  });

  it("keeps the regex where the grammar wants one", () => {
    expect(leaves(parseLazily("/re/; a / b;"))).toEqual([
      "REGEX:/re/", "SEMI:;", "NAME:a", "SLASH:/", "NAME:b", "SEMI:;",
    ]);
  });

  it("negative control: the same input fails without the relex rule", () => {
    expect(() => parseLazily("a / b / c;", WITHOUT_RELEX)).toThrow(GrammarParseError);
  });

  it("negative control: the same input fails from a token array", () => {
    // The rule is there, but a token array cannot be re-read.
    const tokens = new GrammarLexer("a / b / c;", TOKENS).tokenize();
    expect(() => new GrammarParser(tokens, WITH_RELEX).parse()).toThrow(GrammarParseError);
  });

  it("parses like the token-array parser when nothing needs re-reading", () => {
    // Same grammar without relex rules, both ways: same tree, same errors.
    const outcome = (run: () => ASTNode): string[] | string => {
      try {
        return leaves(run());
      } catch (e) {
        return `error: ${(e as Error).message}`;
      }
    };
    for (const source of ["a;", "(a);", "/re/; 1;", "(a) /re/;", "a b"]) {
      const tokens = new GrammarLexer(source, TOKENS).tokenize();
      expect(outcome(() => parseLazily(source, WITHOUT_RELEX)))
        .toEqual(outcome(() => new GrammarParser(tokens, WITHOUT_RELEX).parse()));
    }
  });

  it("refuses pre-parse hooks, which need the whole token list", () => {
    const parser = GrammarParser.withLexer(new GrammarLexer("a;", TOKENS), WITH_RELEX);
    parser.addPreParse((tokens) => tokens);
    expect(() => parser.parse()).toThrow(/Pre-parse hooks need the whole token list/);
  });
});

describe("undo on backtrack", () => {
  it("restores a memoized gap predicate after an alternative re-reads a token", () => {
    const grammar = parseParserGrammar([
      "relex:",
      "  SLASH from REGEX in mode div",
      "program = NAME ( trial | accepted ) ;",
      'trial = gap SLASH NAME SLASH NAME "(" ;',
      "accepted = gap REGEX NAME SEMI ;",
      "gap = @space_after_next ;",
    ].join("\n"));
    const lexer = new GrammarLexer("a /x/ b;", TOKENS, { preserveTokenGaps: true });
    expect(leaves(GrammarParser.withLexer(lexer, grammar).parse())).toEqual([
      "NAME:a", "REGEX:/x/", "NAME:b", "SEMI:;",
    ]);
  });

  it("restores the original tokens for the next alternative", () => {
    // Alternative 1 re-reads `/b/` as SLASH NAME SLASH, then fails at `;`.
    // Alternative 2 needs the original REGEX; without undo it would see a
    // SLASH and fail.
    const grammar = parseParserGrammar([
      "relex:",
      "  SLASH from REGEX in mode div",
      "program = NAME SLASH NAME SLASH NAME SEMI | NAME REGEX SEMI ;",
    ].join("\n"));
    expect(leaves(parseLazily("a /b/ ;", grammar))).toEqual(["NAME:a", "REGEX:/b/", "SEMI:;"]);
  });

  it("undoes re-reads made inside a lookahead", () => {
    const grammar = parseParserGrammar([
      "relex:",
      "  SLASH from REGEX in mode div",
      "program = NAME & ( SLASH NAME ) REGEX SEMI ;",
    ].join("\n"));
    expect(leaves(parseLazily("a /b/ ;", grammar))).toEqual(["NAME:a", "REGEX:/b/", "SEMI:;"]);
  });

  it("undoes re-reads made inside a negative lookahead", () => {
    const grammar = parseParserGrammar([
      "relex:",
      "  SLASH from REGEX in mode div",
      "program = NAME ! ( SLASH NUMBER ) REGEX SEMI ;",
    ].join("\n"));
    expect(leaves(parseLazily("a /b/ ;", grammar))).toEqual(["NAME:a", "REGEX:/b/", "SEMI:;"]);
  });

  it("keeps a left-recursive rule's tokens consistent when growth stops", () => {
    // `e` grows `e SLASH NAME`; the last growth attempt re-reads `/x/` and
    // then fails, so its re-read must be undone before the result is kept.
    const grammar = parseParserGrammar([
      "relex:",
      "  SLASH from REGEX in mode div",
      "program = e REGEX SEMI ;",
      "e = e SLASH NUMBER | NAME ;",
    ].join("\n"));
    expect(leaves(parseLazily("a / 1 /x/ ;", grammar))).toEqual([
      "NAME:a", "SLASH:/", "NUMBER:1", "REGEX:/x/", "SEMI:;",
    ]);
  });
});

describe("memo invalidation", () => {
  it("does not reuse a result computed from the tokens a re-read replaced", () => {
    // Alternative 1 memoizes `w` at token 2 as NAME c (first guess:
    // NAME a, REGEX /b/, NAME c). Alternative 2 re-reads token 1, which
    // makes token 2 NAME b. A stale memo entry would put `c` there.
    const grammar = parseParserGrammar([
      "relex:",
      "  SLASH from REGEX in mode div",
      "program = NAME REGEX w NUMBER | NAME SLASH w SLASH w ;",
      "w = NAME ;",
    ].join("\n"));
    expect(leaves(parseLazily("a /b/ c", grammar))).toEqual([
      "NAME:a", "SLASH:/", "NAME:b", "SLASH:/", "NAME:c",
    ]);
  });

  it("puts back what an undone re-read made stale, so nothing is re-read twice", () => {
    // Each alternative re-reads token 0 and fails. Its failure, memoized
    // for the original tokens, must survive the next alternative's re-read
    // and undo; otherwise the program rule's left-recursion check (which
    // re-runs the body) would repeat every attempt.
    const alternatives = Array.from({ length: 30 }, (_, i) => `r${i}`);
    const grammar = parseParserGrammar([
      "relex:",
      "  SLASH from REGEX in mode div",
      `program = ${alternatives.join(" | ")} | REGEX ;`,
      ...alternatives.map((name) => `${name} = SLASH NUMBER ;`),
    ].join("\n"));
    let attempts = 0;
    const lexer = new GrammarLexer("/b/", TOKENS);
    const counting: ResumableLexer<ReturnType<GrammarLexer["snapshot"]>> = {
      snapshot: () => lexer.snapshot(),
      restore: (state) => lexer.restore(state),
      nextToken: (mode) => {
        if (mode === "div") attempts += 1;
        return lexer.nextToken(mode);
      },
      offset: () => lexer.offset(),
      claim: () => lexer.claim(),
    };
    const parser = GrammarParser.withLexer(counting, grammar);
    expect(leaves(parser.parse())).toEqual(["REGEX:/b/"]);
    expect(parser.relexStats().attempts).toBe(30);
    // The div reading of token 0 is lexed once: every later peek, and
    // every commit, reuses the cached reading.
    expect(attempts).toBe(1);
  });
});

describe("deferred lexing errors", () => {
  it("never matches a LEX_ERROR token, by type or by literal", () => {
    const grammar = parseParserGrammar('program = NAME "@" NAME ;');
    expect(() => parseLazily("a @ b", grammar)).toThrow(GrammarParseError);
    const lexError = parseParserGrammar(`program = NAME ${LEX_ERROR} NAME ;`);
    expect(() => parseLazily("a @ b", lexError)).toThrow(GrammarParseError);
  });

  it("recovers from text that only lexes under the right reading", () => {
    const tokens = parseTokenGrammar([
      "NAME = /[a-z]+/",
      "REGEX = /\\/[^\\/\\n]+\\//",
      "SLASH = /\\//",
      "STRING = /'[^'\\n]*'/",
      "skip:",
      "  WS = /[ \\t]+/",
      "group div:",
      "  SLASH = /\\//",
    ].join("\n"));
    // First guess: NAME a, REGEX "/'/", then `b '` cannot close a STRING:
    // LEX_ERROR. Re-read as division: SLASH, STRING "'/ b '", fine.
    const grammar = parseParserGrammar([
      "relex:",
      "  SLASH from REGEX in mode div",
      "program = NAME SLASH STRING ;",
    ].join("\n"));
    const ast = GrammarParser.withLexer(new GrammarLexer("a /'/ b '", tokens), grammar).parse();
    expect(leaves(ast)).toEqual(["NAME:a", "SLASH:/", "STRING:/ b "]);
  });
});

describe("the re-lex cap", () => {
  it("fails closed once attempts exceed 4 x relexable + 64", () => {
    // Each of 80 alternatives re-reads the same REGEX as SLASH, then fails
    // and undoes it. One relexable token gives a cap of 68.
    const alternatives = Array.from({ length: 80 }, (_, i) => `r${i}`);
    const grammar = parseParserGrammar([
      "relex:",
      "  SLASH from REGEX in mode div",
      `program = ${alternatives.join(" | ")} | REGEX ;`,
      ...alternatives.map((name) => `${name} = SLASH NUMBER ;`),
    ].join("\n"));
    expect(RELEX_CAP_FACTOR * 1 + RELEX_CAP_BASE).toBe(68);
    expect(() => parseLazily("/b/", grammar)).toThrow(/Re-lex limit exceeded \(68 attempts\)/);

    // Negative control: 60 alternatives stay under the cap and parse.
    const fewer = alternatives.slice(0, 60);
    const ok = parseParserGrammar([
      "relex:",
      "  SLASH from REGEX in mode div",
      `program = ${fewer.join(" | ")} | REGEX ;`,
      ...fewer.map((name) => `${name} = SLASH NUMBER ;`),
    ].join("\n"));
    expect(leaves(parseLazily("/b/", ok))).toEqual(["REGEX:/b/"]);
  });
});

describe("separated repetition", () => {
  it("undoes a separator's re-read when no element follows it", () => {
    // `.grammar` text cannot spell `{ x // sep }` yet, so build the rule.
    // list = { NAME // SLASH }+ ; rest = REGEX SEMI | SLASH NUMBER SLASH SEMI
    // On `a /1/;` the separator re-reads `/1/` as SLASH, then NUMBER is no
    // NAME, so the repetition stops; `rest` must see the original REGEX.
    const grammar: ParserGrammar = {
      version: 0,
      relex: [{ target: "SLASH", from: ["REGEX"], mode: "div", lineNumber: 1 }],
      rules: [
        {
          name: "program",
          lineNumber: 2,
          body: {
            type: "sequence",
            elements: [
              { type: "rule_reference", name: "list" },
              { type: "rule_reference", name: "rest" },
            ],
          },
        },
        {
          name: "list",
          lineNumber: 3,
          body: {
            type: "separated_repetition",
            element: { type: "token_reference", name: "NAME" },
            separator: { type: "token_reference", name: "SLASH" },
            atLeastOne: true,
          },
        },
        {
          name: "rest",
          lineNumber: 4,
          body: {
            type: "alternation",
            choices: [
              {
                type: "sequence",
                elements: [
                  { type: "token_reference", name: "REGEX" },
                  { type: "token_reference", name: "SEMI" },
                ],
              },
              {
                type: "sequence",
                elements: [
                  { type: "token_reference", name: "SLASH" },
                  { type: "token_reference", name: "NUMBER" },
                  { type: "token_reference", name: "SLASH" },
                  { type: "token_reference", name: "SEMI" },
                ],
              },
            ],
          },
        },
      ],
    } as unknown as ParserGrammar;
    const lazy = leaves(parseLazily("a /1/;", grammar));
    const fromArray = leaves(new GrammarParser(new GrammarLexer("a /1/;", TOKENS).tokenize(), grammar).parse());
    expect(fromArray).toEqual(["NAME:a", "REGEX:/1/", "SEMI:;"]);
    expect(lazy).toEqual(fromArray);
  });
});

describe("cost", () => {
  function timeParse(statements: number): number {
    const source = "a / b / c;\n".repeat(statements);
    const start = performance.now();
    const ast = parseLazily(source);
    const elapsed = performance.now() - start;
    expect(collectTokens(ast).filter((t) => t.type === "SLASH")).toHaveLength(2 * statements);
    return elapsed;
  }

  it("stays linear with one correction per statement", () => {
    // Each `/ b /` is first lexed as REGEX and corrected. Quadratic memo
    // invalidation took 16 s for 16,000 statements; doubling the input
    // must not come near quadrupling the time.
    // 4x the input: linear is about 4x the time, quadratic about 16x. The
    // best of three runs keeps a slow CI machine's noise out.
    const best = (n: number): number => Math.min(timeParse(n), timeParse(n), timeParse(n));
    timeParse(500); // warm up
    const small = Math.max(best(2000), 1);
    const large = best(8000);
    expect(large / small).toBeLessThan(9);
  });

  it("charges undo and the re-lexing after it against the budget", () => {
    // Descending stacks one accepted re-read per level (QA read as QB);
    // unwinding undoes them one by one, and at each level the fallback
    // re-lexes and reads the whole tail again without re-reading anything.
    // Work is levels x tail; only the checks on undo and on token reads
    // can stop it. (Security review: 8 s for 17 KB before they existed.)
    const tokens = parseTokenGrammar([
      "QA = /q/",
      "NAME = /[a-z]+/",
      "BANG = /!/",
      "skip:",
      "  WS = /[ \\t]+/",
      "group m:",
      "  QB = /q/",
    ].join("\n"));
    const grammar = parseParserGrammar([
      "relex:",
      "  QB from QA in mode m",
      "program = level ;",
      "level = QB level | alt ;",
      "alt = rest BANG ;",
      "rest = item { item } ;",
      "item = NAME | QA ;",
    ].join("\n"));
    // 150 levels stays under the frame limit (7 frames a level, 1,280
    // frames), so the work budget, not the depth limit, is what stops it.
    const source = "q ".repeat(150) + "z ".repeat(7000);
    const start = performance.now();
    expect(() => GrammarParser.withLexer(new GrammarLexer(source, tokens), grammar).parse())
      .toThrow(/Re-lex work budget exceeded/);
    expect(performance.now() - start).toBeLessThan(5000);

    // Negative control: a short tail stays inside the budget and the parse
    // simply fails for want of a BANG.
    expect(() => GrammarParser.withLexer(new GrammarLexer("q ".repeat(5) + "z z", tokens), grammar).parse())
      .toThrow(/Expected/);
  });

  it("charges re-walking memoized results after an undo", () => {
    // Round-3 security review: each undone re-read drops the memo entries
    // computed above it, and `lv = LP lv RP BANG | LP lv RP | mm` then
    // re-walks a long, already-lexed span of `aa` results once per
    // alternative per level. No token is lexed and no re-read attempted,
    // so only charging every parser step can stop it (17 s for 12 KB).
    const tokens = parseTokenGrammar([
      "A = /a/",
      "B = /b/",
      "LP = /\\(/",
      "RP = /\\)/",
      "BANG = /!/",
      "skip:",
      "  WS = /[ \\t]+/",
      "group m:",
      "  Y = /b/",
    ].join("\n"));
    const grammar = parseParserGrammar([
      "relex:",
      "  Y from B in mode m",
      "top = { B } lv ;",
      "lv = LP lv RP BANG | LP lv RP | mm ;",
      "mm = { aa } Y ;",
      "aa = A ;",
    ].join("\n"));
    const attack = (k: number, depth: number, n: number): string =>
      "b ".repeat(k) + "( ".repeat(depth) + "a ".repeat(n) + "b " + ") ".repeat(depth);
    const start = performance.now();
    expect(() => GrammarParser.withLexer(new GrammarLexer(attack(2000, 14, 2000), tokens), grammar).parse())
      .toThrow(/Re-lex work budget exceeded/);
    expect(performance.now() - start).toBeLessThan(5000);

    // Negative control: shallow nesting is ordinary work and parses.
    const ok = GrammarParser.withLexer(new GrammarLexer(attack(3, 2, 5), tokens), grammar);
    expect(collectTokens(ok.parse()).filter((t) => t.type === "Y")).toHaveLength(1);
  });

  it("tries a reading without moving the overrides after it", () => {
    // Round-4 security review: a failed attempt used to commit the re-read
    // and undo it, moving every accepted override after the token twice,
    // uncharged. The left-recursion grow loop puts `walk` below n accepted
    // Q re-reads and it tries Y-from-Q at each one: O(n^2), 28 s for 16 KB.
    const tokens = parseTokenGrammar([
      "X = /x/", "SEMI = /;/", "STOP = /!/", "Y = /y/",
      "group q:", "  Q = /x/",
      "group r:", "  R = /x/",
    ].join("\n"));
    const grammar = parseParserGrammar([
      "relex:",
      "  Q from X in mode q",
      "  Y from Q in mode r",
      "file = e ;",
      "e = walk STOP | e SEMI | qs ;",
      "qs = Q { Q } ;",
      'walk = { Y | "x" } ;',
    ].join("\n"));
    const run = (n: number): { ms: number; work: number } => {
      const parser = GrammarParser.withLexer(new GrammarLexer("x".repeat(n) + ";", tokens), grammar);
      const start = performance.now();
      const ast = parser.parse();
      const ms = performance.now() - start;
      expect(collectTokens(ast).filter((t) => t.type === "Q")).toHaveLength(n);
      return { ms, work: parser.relexStats().work };
    };
    run(500); // warm up
    const small = run(4000);
    const large = run(16000);
    // Linear: 4x the input is about 4x the work and well under 16x the time.
    expect(large.work / small.work).toBeLessThan(4.5);
    expect(large.ms).toBeLessThan(Math.max(16 * small.ms, 2000));
  });

  it("charges skipped newlines once anything was re-read", () => {
    // Round-4 security review (LOW): skipping a run of NEWLINE tokens was
    // one charged step, so each left-recursion growth re-skipped m newlines
    // for free. Each skipped newline is a step now; this input fails closed.
    const tokens = parseTokenGrammar(
      ["X = /x/", "SEMI = /;/", "STOP = /!/", "group q:", "  Q = /x/"].join("\n"),
    );
    const grammar = parseParserGrammar(
      ["relex:", "  Q from X in mode q", "file = Q e ;", 'e = "x" STOP | e ";" | "x" ;'].join("\n"),
    );
    const parse = (n: number) =>
      GrammarParser.withLexer(new GrammarLexer("xx" + "\n".repeat(n) + ";".repeat(n), tokens), grammar);
    const start = performance.now();
    expect(() => parse(16000).parse()).toThrow(/Re-lex work budget exceeded/);
    expect(performance.now() - start).toBeLessThan(5000);
    // Negative control: a short input parses.
    const ok = parse(5);
    expect(collectTokens(ok.parse()).filter((t) => t.value === ";")).toHaveLength(5);
  });

  it("does not redo the lexer's work at a position it keeps trying", () => {
    // Fifth security review: the grow loop retries `Y STOP` at one position
    // once per growth, and each failing peek re-did the lexer's work there:
    // skipping a long whitespace run (A) or a pattern that scans to the end
    // of the input and fails (B), for one unit each. 1 MB took 24 s at 7% of
    // the budget. Readings are cached now, so the lexer runs about once per
    // token, and the characters it skips are charged.
    const counted = (text: string, tokens: ReturnType<typeof parseTokenGrammar>) => {
      const lexer = new GrammarLexer(text, tokens);
      const calls = { n: 0 };
      const wrapped: ResumableLexer<ReturnType<GrammarLexer["snapshot"]>> = {
        snapshot: () => lexer.snapshot(),
        restore: (state) => lexer.restore(state),
        nextToken: (mode) => {
          calls.n += 1;
          return lexer.nextToken(mode);
        },
        offset: () => lexer.offset(),
        claim: () => lexer.claim(),
      };
      return { wrapped, calls };
    };
    // k growths of a left-recursive rule build a tree k + 1 nodes tall, and
    // the parser refuses a tree taller than DEFAULT_MAX_RULE_DEPTH (256), so
    // k stays under it. (This test used k = 4000 before the depth limit.)
    // The whitespace run, not k, is what made each retry expensive.
    const k = 250;

    const triviaTokens = parseTokenGrammar(
      ["X = /x/", "STOP = /!/", "Y = /y/", "group q:", "  Q = /x/", "group r:", "  R = /x/"].join("\n"),
    );
    const triviaGrammar = parseParserGrammar([
      "relex:", "  Q from X in mode q", "  Y from X in mode r",
      "file = Q e ;", 'e = Y STOP | e "x" | "x" ;',
    ].join("\n"));
    const a = counted("x" + " ".repeat(1 << 18) + "x".repeat(k), triviaTokens);
    const pa = GrammarParser.withLexer(a.wrapped, triviaGrammar);
    pa.parse();
    expect(a.calls.n).toBeLessThan(3 * k);
    expect(pa.relexStats().work).toBeGreaterThan(1 << 18); // the whitespace is charged

    const scanTokens = parseTokenGrammar([
      "X = /x/", "SL = /\\//", "STOP = /!/", "Y = /y/", "group q:", "  Q = /x/",
      "group r:", "  RX = /\\/[^\\/\\n]+\\//", "  SL2 = /\\//",
    ].join("\n"));
    const scanGrammar = parseParserGrammar([
      "relex:", "  Q from X in mode q", "  Y from SL in mode r",
      "file = Q e ;", 'e = Y STOP | e "x" | "/" ;',
    ].join("\n"));
    const b = counted("x/" + "x".repeat(k) + " ".repeat(1 << 18), scanTokens);
    const pb = GrammarParser.withLexer(b.wrapped, scanGrammar);
    pb.parse();
    expect(b.calls.n).toBeLessThan(3 * k);
  });

  it("leaves real code far inside the budget (ES2025 calibration)", () => {
    // Every file of the ES2025 number-log corpus that parses, repeated, with
    // a misprediction first (`)` then a regex) so the whole parse is
    // charged. Ordinary code costs about 1.2 x rules x tokens; the budget
    // allows RELEX_WORK_FACTOR (16) x rules x tokens.
    const dir = join(GRAMMARS, "ecmascript");
    const tokens = parseTokenGrammar(readFileSync(join(dir, "es2025.tokens"), "utf-8"));
    const grammar = parseParserGrammar(
      "relex:\n  REGEX from SLASH | SLASH_EQUALS in mode default\n  SLASH from REGEX in mode div\n" +
        readFileSync(join(dir, "es2025.grammar"), "utf-8"),
    );
    const corpus = join(dir, "corpus", "es-number-log");
    let program = "";
    for (const file of readdirSync(corpus).filter((f) => f.endsWith(".js")).sort()) {
      const text = readFileSync(join(corpus, file), "utf-8");
      try {
        GrammarParser.withLexer(new GrammarLexer(text, tokens), grammar).parse();
        program += `${text}\n`;
      } catch {
        // reject_* files and ASI cases (no F11 in TypeScript yet) are skipped.
      }
    }
    expect(program.length).toBeGreaterThan(500);
    const source = `if (x) /re/.test(s);\n${program.repeat(20)}`;
    const parser = GrammarParser.withLexer(new GrammarLexer(source, tokens), grammar);
    parser.parse();
    const stats = parser.relexStats();
    const tokenCount = new GrammarLexer(source, tokens).tokenize().length;
    expect(stats.attempts).toBeGreaterThan(0);
    const perRuleToken = stats.work / (grammar.rules.length * tokenCount);
    expect(perRuleToken).toBeLessThan(RELEX_WORK_FACTOR / 4);
    expect(stats.work).toBeLessThan(stats.budget / 4);
  });

  it("is single-use when built withLexer", () => {
    const parser = GrammarParser.withLexer(new GrammarLexer("a;", TOKENS), WITH_RELEX);
    parser.parse();
    expect(() => parser.parse()).toThrow(/already ran/);
    expect(new GrammarParser([], WITH_RELEX).relexStats()).toEqual({ attempts: 0, work: 0, budget: 0 });
  });

  it("fails closed when re-reading costs more than the work budget", () => {
    // A token source that reports huge lexing work trips the budget on the
    // first attempt; a parse never runs past it.
    const inner = new LexerTokenSource(new GrammarLexer("a /b/ c;", TOKENS), ["REGEX"]);
    let relexed = false;
    const expensive = {
      tokenAt: (i: number) => inner.tokenAt(i),
      relexAt: (i: number, mode: string) => {
        relexed = true;
        return inner.relexAt(i, mode);
      },
      peekAt: (i: number, mode: string) => inner.peekAt(i, mode),
      undo: (record: Parameters<typeof inner.undo>[0]) => inner.undo(record),
      relexableCount: () => inner.relexableCount(),
      tokensSeen: () => inner.tokensSeen(),
      charsSeen: () => inner.charsSeen(),
      // Huge work appears only once something was re-read.
      workCount: () => inner.workCount() + (relexed ? 1e12 : 0),
    };
    const parser = new GrammarParser([], WITH_RELEX, { _source: expensive });
    expect(() => parser.parse()).toThrow(/Re-lex work budget exceeded/);
  });
});

describe("LexerTokenSource", () => {
  function source(text: string): LexerTokenSource<unknown> {
    return new LexerTokenSource(new GrammarLexer(text, TOKENS), ["REGEX"]);
  }
  const all = (s: LexerTokenSource<unknown>): string[] => {
    const out: string[] = [];
    for (let i = 0; ; i++) {
      const t = s.tokenAt(i);
      out.push(`${t.type}:${t.value}`);
      if (t.type === "EOF") return out;
    }
  };

  it("answers EOF past the end", () => {
    const s = source("a");
    expect(s.tokenAt(5).type).toBe("EOF");
    expect(s.tokenAt(1).type).toBe("EOF");
  });

  it("re-reads and undoes deterministically", () => {
    const s = source("a /b/ c");
    const before = all(s);
    const { token, undo } = s.relexAt(1, "div");
    expect(token).toMatchObject({ type: "SLASH", value: "/" });
    expect(all(s)).toEqual(["NAME:a", "SLASH:/", "NAME:b", "SLASH:/", "NAME:c", "EOF:"]);
    s.undo(undo);
    expect(all(s)).toEqual(before);
  });

  it("restores later re-reads when an earlier one is undone", () => {
    // Re-read token 3, then token 1 (which drops the override at 3), then
    // undo token 1: the override at 3 must come back.
    const s = source("a /b/ c /d/ e");
    expect(all(s)).toEqual(["NAME:a", "REGEX:/b/", "NAME:c", "REGEX:/d/", "NAME:e", "EOF:"]);
    s.relexAt(3, "div");
    const afterLater = all(s);
    expect(afterLater).toEqual([
      "NAME:a", "REGEX:/b/", "NAME:c", "SLASH:/", "NAME:d", "SLASH:/", "NAME:e", "EOF:",
    ]);
    const early = s.relexAt(1, "div");
    s.undo(early.undo);
    expect(all(s)).toEqual(afterLater);
  });

  it("refuses to re-read a token it kept no state for", () => {
    const s = source("a /b/");
    expect(() => s.relexAt(0, "div")).toThrow(/cannot be re-read/);
    expect(() => s.relexAt(9, "div")).toThrow(/cannot be re-read/);
  });

  it("peeks at a reading without changing anything", () => {
    const s = source("a /b/ c");
    const before = all(s);
    const work = s.workCount();
    const peeked = s.peekAt(1, "div");
    expect(`${peeked.type}:${peeked.value}`).toBe("SLASH:/");
    // One unit plus the characters consumed (" /").
    expect(s.workCount()).toBe(work + 1 + 2);
    s.peekAt(1, "div");
    expect(s.workCount()).toBe(work + 1 + 2 + 1); // cached the second time
    expect(all(s)).toEqual(before);
    // The committed reading is the one peeked at.
    expect(s.relexAt(1, "div").token).toEqual(peeked);
    expect(() => s.peekAt(0, "div")).toThrow(/cannot be re-read/);
  });

  it("charges moving overrides to the work count", () => {
    // Re-reading in the default mode keeps the tokens, so the indices hold.
    const s = source("/a/ /b/ /c/");
    all(s);
    s.relexAt(1, "default");
    s.relexAt(2, "default");
    const work = s.workCount();
    // Re-reading token 0 moves the two later overrides into the record.
    const { undo } = s.relexAt(0, "default");
    expect(undo.saved).toHaveLength(2);
    const afterRelex = s.workCount();
    expect(afterRelex - work).toBeGreaterThanOrEqual(2);
    s.undo(undo);
    expect(s.workCount() - afterRelex).toBeGreaterThanOrEqual(2);
  });

  it("counts relexable tokens once, however often they are re-lexed", () => {
    const s = source("/a/ /b/");
    all(s);
    expect(s.relexableCount()).toBe(2);
    const { undo } = s.relexAt(0, "div");
    all(s);
    s.undo(undo);
    all(s);
    expect(s.relexableCount()).toBe(2);
  });

  it("drives any lexer with snapshot, restore and nextToken", () => {
    // A scripted lexer: proves the source depends only on the interface.
    const script: Token[] = [
      { type: "A", value: "a", line: 1, column: 1 },
      { type: "EOF", value: "", line: 1, column: 2 },
    ];
    let at = 0;
    const lexer: ResumableLexer<number> = {
      snapshot: () => at,
      restore: (state) => {
        at = state;
      },
      nextToken: () => script[Math.min(at++, script.length - 1)],
      offset: () => at,
      claim: () => true,
    };
    const s = new LexerTokenSource(lexer, []);
    expect(s.tokenAt(0).type).toBe("A");
    expect(s.tokenAt(1).type).toBe("EOF");
    expect(s.charsSeen()).toBe(2);
  });

  it("refuses a lexer whose offset is not a position", () => {
    for (const bad of [Number.NaN, -1, 1.5, Infinity]) {
      const lexer: ResumableLexer<number> = {
        snapshot: () => 0,
        restore: () => {},
        nextToken: () => ({ type: "EOF", value: "", line: 1, column: 1 }),
        offset: () => bad,
        claim: () => true,
      };
      expect(() => new LexerTokenSource(lexer, []).tokenAt(0)).toThrow(/offset\(\) returned/);
    }
    // Offsets read: construction (0), the state before token 0 and the
    // start of its lex (0, 0), its end (5); the state before token 1 and
    // the start of its lex (5, 5), its end: 2, backwards.
    const offsets = [0, 0, 0, 5, 5, 5, 2];
    let lexes = 0;
    const backwards: ResumableLexer<number> = {
      snapshot: () => 0,
      restore: () => {},
      nextToken: () => (lexes++ === 0
        ? { type: "A", value: "a", line: 1, column: 1 }
        : { type: "EOF", value: "", line: 1, column: 2 }),
      offset: () => offsets.shift() ?? 2,
      claim: () => true,
    };
    expect(() => new LexerTokenSource(backwards, []).tokenAt(1)).toThrow(/moved backwards/);
  });

  it("reuses a reading instead of lexing it again", () => {
    // Fifth security review: re-trying one position re-did the lexer's work
    // there each time. A cached reading costs one unit, whatever its size.
    const s = new LexerTokenSource(
      new GrammarLexer("a" + " ".repeat(10000) + "/b/", TOKENS),
      ["REGEX"],
    );
    s.tokenAt(2);
    const first = s.workCount();
    s.peekAt(1, "div");
    const once = s.workCount() - first;
    expect(once).toBeGreaterThan(10000); // the whitespace is charged
    for (let i = 0; i < 100; i++) s.peekAt(1, "div");
    expect(s.workCount() - first - once).toBe(100);
    // Committing reuses the peeked reading too.
    const before = s.workCount();
    expect(s.relexAt(1, "div").token.type).toBe("SLASH");
    expect(s.workCount() - before).toBeLessThan(10);
    expect(s.charsSeen()).toBeGreaterThan(10000);
  });
});
