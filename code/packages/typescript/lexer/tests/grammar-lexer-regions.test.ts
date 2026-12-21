/**
 * Tests for F10 bracket-scoped regions
 * ====================================
 *
 * A template substitution `` `a${ expr }b` `` ends at the `}` found at the
 * brace depth where `${` opened it. In between, `expr` is ordinary code:
 * its own transitions switch between the regex and division modes, and its
 * own braces (an object literal, a block in an arrow function) nest. A flat
 * mode cannot remember "the next `}` at depth d ends the substitution", so
 * the F10 amendment adds region frames:
 *
 *   on TEMPLATE_HEAD   -> open-region template on brace, set-mode default
 *   on TEMPLATE_MIDDLE -> set-mode default
 *   on TEMPLATE_TAIL   -> close-region, set-mode div
 *
 * The properties under test:
 *
 *   1. Closers. At the region's own depth the region group is tried first,
 *      so `}b`` is TEMPLATE_TAIL whatever mode the expression left behind.
 *   2. Nesting. Braces inside the substitution are ordinary; templates
 *      inside a substitution open their own frames.
 *   3. Other bracket kinds. A region scoped to parentheses works the same
 *      way (`"a\(f(x))b"`).
 *   4. State. Frames are part of an F12 snapshot, and the one-at-a-time
 *      API reproduces tokenize().
 *   5. Limits. More than MAX_REGION_FRAMES open frames is a LexerError.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";

import {
  MAX_REGION_FRAMES,
  parseTokenGrammar,
  type TokenGrammar,
} from "@coding-adventures/grammar-tools";

import { GrammarLexer, LEX_ERROR } from "../src/grammar-lexer.js";
import { LexerError } from "../src/tokenizer.js";
import type { Token } from "../src/token.js";

/**
 * A miniature ECMAScript: names, numbers, `/` as regex or division, a few
 * punctuators, and template literals with substitutions. Template text has
 * no escapes here; the ES grammars carry the full patterns.
 */
function templateGrammar(): TokenGrammar {
  return parseTokenGrammar(
    [
      "TEMPLATE_NO_SUB = /`[^`$]*`/",
      "TEMPLATE_HEAD = /`[^`$]*\\$\\{/",
      "NAME = /[A-Za-z_]+/",
      "NUMBER = /[0-9]+/",
      'STRING = /"[^"]*"/',
      "REGEX = /\\/[^\\/\\n]+\\//",
      'PLUS = "+"',
      'LBRACE = "{"',
      'RBRACE = "}"',
      'LPAREN = "("',
      'RPAREN = ")"',
      'COLON = ":"',
      'DOT = "."',
      'ARROW = "=>"',
      "skip:",
      "  WS = /[ \\t\\n]+/",
      "group div:",
      '  SLASH = "/"',
      "group template:",
      "  TEMPLATE_MIDDLE = /\\}[^`$]*\\$\\{/",
      "  TEMPLATE_TAIL = /\\}[^`$]*`/",
      "start_mode: default",
      "transitions:",
      "  on (NAME | NUMBER | RPAREN | RBRACE | TEMPLATE_NO_SUB) -> set-mode div",
      "  on (PLUS | LBRACE | LPAREN | COLON | DOT | ARROW | SLASH | REGEX) -> set-mode default",
      "  on TEMPLATE_HEAD -> open-region template on brace, set-mode default",
      "  on TEMPLATE_MIDDLE -> set-mode default",
      "  on TEMPLATE_TAIL -> close-region, set-mode div",
    ].join("\n"),
  );
}

function types(tokens: Token[]): string[] {
  return tokens.map((t) => t.type);
}

function lex(source: string, grammar = templateGrammar()): Token[] {
  return new GrammarLexer(source, grammar).tokenize();
}

/** Pull tokens with nextToken() until EOF (inclusive). */
function pullAll(lexer: GrammarLexer): Token[] {
  const out: Token[] = [];
  for (;;) {
    const token = lexer.nextToken();
    out.push(token);
    if (token.type === "EOF") return out;
  }
}

const CASES: Array<[string, string[]]> = [
  ["`a${b + 1}c`", ["TEMPLATE_HEAD", "NAME", "PLUS", "NUMBER", "TEMPLATE_TAIL", "EOF"]],
  ["`a${b / 2}c`", ["TEMPLATE_HEAD", "NAME", "SLASH", "NUMBER", "TEMPLATE_TAIL", "EOF"]],
  ["`a${f(x)}c`", ["TEMPLATE_HEAD", "NAME", "LPAREN", "NAME", "RPAREN", "TEMPLATE_TAIL", "EOF"]],
  ["`a${}b`", ["TEMPLATE_HEAD", "TEMPLATE_TAIL", "EOF"]],
  ["`a${x}b${y}c`", ["TEMPLATE_HEAD", "NAME", "TEMPLATE_MIDDLE", "NAME", "TEMPLATE_TAIL", "EOF"]],
  // An object literal inside the substitution: its `}` is at depth 1.
  ["`a${ {x: 1}.x }b`", [
    "TEMPLATE_HEAD", "LBRACE", "NAME", "COLON", "NUMBER", "RBRACE", "DOT", "NAME",
    "TEMPLATE_TAIL", "EOF",
  ]],
  // A template inside a substitution opens a second frame at the same depth.
  ["`a${ `b${c}d` }e`", [
    "TEMPLATE_HEAD", "TEMPLATE_HEAD", "NAME", "TEMPLATE_TAIL", "TEMPLATE_TAIL", "EOF",
  ]],
  // ...and inside braces inside a substitution, at a deeper level.
  ["`a${ f({k: `x${1}y`}) }z`", [
    "TEMPLATE_HEAD", "NAME", "LPAREN", "LBRACE", "NAME", "COLON",
    "TEMPLATE_HEAD", "NUMBER", "TEMPLATE_TAIL",
    "RBRACE", "RPAREN", "TEMPLATE_TAIL", "EOF",
  ]],
  // An arrow function with a block body inside a substitution.
  ["`${ () => { x } }!`", [
    "TEMPLATE_HEAD", "LPAREN", "RPAREN", "ARROW", "LBRACE", "NAME", "RBRACE",
    "TEMPLATE_TAIL", "EOF",
  ]],
  // After the template the division mode governs, as it does after a name.
  ["`a${b}c` / 2", ["TEMPLATE_HEAD", "NAME", "TEMPLATE_TAIL", "SLASH", "NUMBER", "EOF"]],
  // Outside every region `}` is an ordinary brace.
  ["{ x }", ["LBRACE", "NAME", "RBRACE", "EOF"]],
  ["`plain` / 2", ["TEMPLATE_NO_SUB", "SLASH", "NUMBER", "EOF"]],
  // A string whose text is a brace is not a brace: depths count the raw
  // lexeme `"}"`, not the value `}` left once the quotes are stripped.
  ['`a${ {x: "}"} }b`', [
    "TEMPLATE_HEAD", "LBRACE", "NAME", "COLON", "STRING", "RBRACE", "TEMPLATE_TAIL", "EOF",
  ]],
  ['`a${ "{" }b`', ["TEMPLATE_HEAD", "STRING", "TEMPLATE_TAIL", "EOF"]],
];

describe("F10 regions: template substitutions", () => {
  for (const [source, expected] of CASES) {
    it(`tokenize() reads ${JSON.stringify(source)}`, () => {
      expect(types(lex(source))).toEqual(expected);
    });

    it(`nextToken() reproduces tokenize() for ${JSON.stringify(source)}`, () => {
      const whole = lex(source);
      const pulled = pullAll(new GrammarLexer(source, templateGrammar()));
      expect(pulled).toEqual(whole);
    });
  }

  it("keeps the text of each piece", () => {
    const tokens = lex("`a${b}c${d}e`");
    expect(tokens.map((t) => t.value)).toEqual(["`a${", "b", "}c${", "d", "}e`", ""]);
  });

  it("an unclosed region is not an error", () => {
    // The parser reports the missing closer; the lexer just reaches EOF.
    expect(types(lex("`a${x"))).toEqual(["TEMPLATE_HEAD", "NAME", "EOF"]);
  });

  it("the region is tried before a per-token mode override", () => {
    // The parser may ask for one token in another mode (F12); at the
    // region's own depth the closer still wins.
    const lexer = new GrammarLexer("`a${b}c`", templateGrammar());
    expect(lexer.nextToken().type).toBe("TEMPLATE_HEAD");
    expect(lexer.nextToken().type).toBe("NAME");
    expect(lexer.nextToken("div").type).toBe("TEMPLATE_TAIL");
  });
});

describe("F10 regions: other bracket kinds", () => {
  // String interpolation scoped to parentheses, as in `"a\(f(x))b"`.
  function parenGrammar(): TokenGrammar {
    return parseTokenGrammar(
      [
        "STR_HEAD = /\"[^\"\\\\]*\\\\\\(/",
        "STRING_PLAIN = /\"[^\"\\\\]*\"/",
        "NAME = /[a-z]+/",
        'LPAREN = "("',
        'RPAREN = ")"',
        "group interp:",
        "  STR_TAIL = /\\)[^\"\\\\]*\"/",
        "transitions:",
        "  on STR_HEAD -> open-region interp on paren",
        "  on STR_TAIL -> close-region",
      ].join("\n"),
    );
  }

  it("closes at the paren depth where it opened", () => {
    expect(types(lex('"a\\(f(x))b"', parenGrammar()))).toEqual([
      "STR_HEAD", "NAME", "LPAREN", "NAME", "RPAREN", "STR_TAIL", "EOF",
    ]);
  });

  it("a brace region ignores paren depth and vice versa", () => {
    // Inside a brace region, parentheses never reach the closer's check.
    expect(types(lex("`${ (x) }`"))).toEqual([
      "TEMPLATE_HEAD", "LPAREN", "NAME", "RPAREN", "TEMPLATE_TAIL", "EOF",
    ]);
  });
});

describe("F10 regions: edge cases", () => {
  it("close-region with no frame open is a no-op", () => {
    const grammar = parseTokenGrammar(
      ['NAME = /[a-z]+/', "skip:", "  WS = / +/", "transitions:", "  on NAME -> close-region"].join("\n"),
    );
    expect(types(lex("a b", grammar))).toEqual(["NAME", "NAME", "EOF"]);
  });

  it("a frame naming a group the grammar lacks has no effect", () => {
    // Validation reports the undeclared group; an unvalidated grammar must
    // still lex, reading `}` as an ordinary brace.
    const grammar = parseTokenGrammar(
      [
        'OPEN = "<"',
        'RBRACE = "}"',
        "transitions:",
        "  on OPEN -> open-region ghost on brace",
      ].join("\n"),
    );
    expect(types(lex("<}", grammar))).toEqual(["OPEN", "RBRACE", "EOF"]);
  });

  it("the region group is exclusive: no default fall-through at its depth", () => {
    // After `a` the active mode is div. Were the region group to inherit
    // the default patterns, REGEX would read `/ 2 /` before div's SLASH.
    expect(types(lex("`${a / 2 / 3}`"))).toEqual([
      "TEMPLATE_HEAD", "NAME", "SLASH", "NUMBER", "SLASH", "NUMBER", "TEMPLATE_TAIL", "EOF",
    ]);
  });

  it.each([
    ["toString"],
    ["__proto__"],
    ["curly"],
    [undefined],
  ])("refuses an open_region with bracket kind %s at construction", (bracket) => {
    // A grammar object that skipped parseTokenGrammar: without the check, a
    // bracket like "toString" would make the region apply at every depth.
    const grammar = parseTokenGrammar('OPEN = "<"\ngroup g:\n  X = "x"');
    const bad = {
      ...grammar,
      transitions: [{
        onTokens: ["OPEN"],
        actions: [{ kind: "open_region", target: "g", bracket }],
        lineNumber: 7,
      }],
    } as unknown as TokenGrammar;
    expect(() => new GrammarLexer("<", bad)).toThrow(/open-region on line 7/);
  });

  it("refuses an open_region without a group at construction", () => {
    const grammar = parseTokenGrammar('OPEN = "<"');
    const bad = {
      ...grammar,
      transitions: [{ onTokens: ["OPEN"], actions: [{ kind: "open_region", bracket: "brace" }], lineNumber: 3 }],
    } as unknown as TokenGrammar;
    expect(() => new GrammarLexer("<", bad)).toThrow(/needs a group/);
  });

  it("a string that reads as a bracket does not hold a line open in indentation mode", () => {
    // The implicit line joining inside brackets counts raw lexemes too.
    const grammar = parseTokenGrammar(
      ["mode: indentation", "NAME = /[a-z]+/", 'STRING = /"[^"]*"/', 'LPAREN = "("', 'RPAREN = ")"', "skip:", "  WS = / +/"].join("\n"),
    );
    expect(types(lex('a "("\nb\n', grammar))).toEqual([
      "NAME", "STRING", "NEWLINE", "NAME", "NEWLINE", "EOF",
    ]);
  });

  it(`allows ${MAX_REGION_FRAMES} open frames`, () => {
    const tokens = lex("`${".repeat(MAX_REGION_FRAMES));
    expect(tokens).toHaveLength(MAX_REGION_FRAMES + 1);
  });

  it(`refuses frame ${MAX_REGION_FRAMES + 1} with a LexerError`, () => {
    expect(() => lex("`${".repeat(MAX_REGION_FRAMES + 1))).toThrow(LexerError);
    expect(() => lex("`${".repeat(MAX_REGION_FRAMES + 1))).toThrow(/Too many nested regions/);
    const lexer = new GrammarLexer("`${".repeat(MAX_REGION_FRAMES + 1), templateGrammar());
    expect(() => pullAll(lexer)).toThrow(/Too many nested regions/);
  });

  it("works in indentation mode too", () => {
    const grammar = parseTokenGrammar(
      [
        "mode: indentation",
        "TEMPLATE_HEAD = /`[^`$]*\\$\\{/",
        "NAME = /[a-z]+/",
        'RBRACE = "}"',
        "skip:",
        "  WS = / +/",
        "group template:",
        "  TEMPLATE_TAIL = /\\}[^`$]*`/",
        "transitions:",
        "  on TEMPLATE_HEAD -> open-region template on brace",
        "  on TEMPLATE_TAIL -> close-region",
      ].join("\n"),
    );
    expect(types(lex("`a${b}c`\n", grammar))).toEqual([
      "TEMPLATE_HEAD", "NAME", "TEMPLATE_TAIL", "NEWLINE", "EOF",
    ]);
  });
});

describe("F10 regions: leaving a region without its closer", () => {
  it("a plain closing bracket at the region's depth pops the frame", () => {
    const lexer = new GrammarLexer("`a${ x } }", templateGrammar());
    expect(lexer.nextToken().type).toBe("TEMPLATE_HEAD");
    expect(lexer.nextToken().type).toBe("NAME");
    expect(lexer.snapshot().regionFrames).toHaveLength(1);
    // No backtick follows, so `}` is no template tail: the template is
    // unterminated, and this brace closes the level that contained it.
    expect(lexer.nextToken().type).toBe("RBRACE");
    expect(lexer.snapshot().regionFrames).toEqual([]);
    expect(lexer.nextToken().type).toBe("RBRACE");
  });

  it("pops every frame of that kind at that depth", () => {
    const lexer = new GrammarLexer("`a${ `b${ }", templateGrammar());
    lexer.nextToken();
    lexer.nextToken();
    expect(lexer.snapshot().regionFrames).toHaveLength(2);
    expect(lexer.nextToken().type).toBe("RBRACE");
    expect(lexer.snapshot().regionFrames).toEqual([]);
  });

  it("a deeper closing bracket leaves the frame alone", () => {
    const lexer = new GrammarLexer("`a${ { } }b`", templateGrammar());
    expect(types(pullAll(lexer))).toEqual([
      "TEMPLATE_HEAD", "LBRACE", "RBRACE", "TEMPLATE_TAIL", "EOF",
    ]);
  });

  it("a closing bracket of another kind leaves the frame alone", () => {
    const lexer = new GrammarLexer("`a${ ) }b`", templateGrammar());
    expect(types(pullAll(lexer))).toEqual(["TEMPLATE_HEAD", "RPAREN", "TEMPLATE_TAIL", "EOF"]);
  });

  it("a single-character closer from the region group itself is not a leave", () => {
    // The region's own closer is `)`: matching it must not also pop the
    // frame as an ordinary bracket would (close-region pops it, once).
    const grammar = parseTokenGrammar(
      [
        'OPEN = "<("',
        'OPEN_OUTER = "<<"',
        "NAME = /[a-z]+/",
        'RPAREN = ")"',
        "group interp:",
        '  CLOSE = ")"',
        "transitions:",
        "  on (OPEN | OPEN_OUTER) -> open-region interp on paren",
        "  on CLOSE -> close-region",
      ].join("\n"),
    );
    const lexer = new GrammarLexer("<<<(a)", grammar);
    expect(types(pullAll(lexer))).toEqual(["OPEN_OUTER", "OPEN", "NAME", "CLOSE", "EOF"]);
    const again = new GrammarLexer("<<<(a)", grammar);
    for (let i = 0; i < 4; i++) again.nextToken();
    expect(again.snapshot().regionFrames).toHaveLength(1);
  });

  it("pops the frame even when the bracket is read by a longer token", () => {
    // `}}` is listed before `}`: the bracket at the region's depth is never
    // a single-character RBRACE, yet the region is still left.
    const grammar = parseTokenGrammar(
      [
        "TEMPLATE_HEAD = /`[^`$]*\\$\\{/",
        'RR = "}}"',
        'RBRACE = "}"',
        "group template:",
        "  TEMPLATE_TAIL = /\\}[^`$]*`/",
        "transitions:",
        "  on TEMPLATE_HEAD -> open-region template on brace",
        "  on TEMPLATE_TAIL -> close-region",
      ].join("\n"),
    );
    const lexer = new GrammarLexer("`${}}", grammar);
    expect(lexer.nextToken().type).toBe("TEMPLATE_HEAD");
    expect(lexer.nextToken().type).toBe("RR");
    expect(lexer.snapshot().regionFrames).toEqual([]);
  });

  it("pops the frame even when the bracket becomes a LEX_ERROR", () => {
    // A parser-chosen mode that cannot read `}` at all.
    const grammar = parseTokenGrammar(
      [
        "TEMPLATE_HEAD = /`[^`$]*\\$\\{/",
        'RBRACE = "}"',
        "group re:",
        "  REGEX = /\\/[^\\/]+\\//",
        "group template:",
        "  TEMPLATE_TAIL = /\\}[^`$]*`/",
        "transitions:",
        "  on TEMPLATE_HEAD -> open-region template on brace",
        "  on TEMPLATE_TAIL -> close-region",
      ].join("\n"),
    );
    const lexer = new GrammarLexer("`${}}", grammar);
    expect(lexer.nextToken().type).toBe("TEMPLATE_HEAD");
    expect(lexer.nextToken("re").type).toBe(LEX_ERROR);
    expect(lexer.snapshot().regionFrames).toEqual([]);
  });

  it("an unterminated region is linear on the one-at-a-time path too", () => {
    const grammar = parseTokenGrammar(
      [
        "TEMPLATE_HEAD = /`[^`$]*\\$\\{/",
        'RBRACE = "}"',
        "group re:",
        "  REGEX = /\\/[^\\/]+\\//",
        "group template:",
        "  TEMPLATE_TAIL = /\\}[^`$]*`/",
        "transitions:",
        "  on TEMPLATE_HEAD -> open-region template on brace",
      ].join("\n"),
    );
    const n = 100_000;
    const lexer = new GrammarLexer("`${" + "}".repeat(n), grammar);
    const started = performance.now();
    lexer.nextToken();
    for (let i = 0; i < n; i++) lexer.nextToken("re");
    expect(lexer.nextToken().type).toBe("EOF");
    expect(performance.now() - started).toBeLessThan(3_000);
  });

  it("an unterminated template followed by many braces lexes in linear time", () => {
    // Each `}` would otherwise rescan to the end of the input for a
    // backtick: 100k braces took about ten seconds before this rule.
    const n = 100_000;
    const source = "`${" + "}".repeat(n);
    const started = performance.now();
    const tokens = lex(source);
    const elapsed = performance.now() - started;
    expect(tokens).toHaveLength(n + 2);
    expect(elapsed).toBeLessThan(3_000);
  });
});

describe("F10 regions: F12 snapshots", () => {
  it("a snapshot records the open frames", () => {
    const lexer = new GrammarLexer("`a${ `b${c}d` }e`", templateGrammar());
    expect(lexer.snapshot().regionFrames).toEqual([]);
    lexer.nextToken(); // outer head
    lexer.nextToken(); // inner head
    const frames = lexer.snapshot().regionFrames;
    expect(frames).toEqual([
      { group: "template", kind: "brace", depth: 0 },
      { group: "template", kind: "brace", depth: 0 },
    ]);
    expect(Object.isFrozen(frames)).toBe(true);
    expect(Object.isFrozen(frames[0])).toBe(true);
  });

  it("restore() brings back frames that a closer popped", () => {
    const lexer = new GrammarLexer("`a${b}c` }", templateGrammar());
    lexer.nextToken(); // TEMPLATE_HEAD
    lexer.nextToken(); // NAME
    const beforeTail = lexer.snapshot();
    const rest = [lexer.nextToken(), lexer.nextToken(), lexer.nextToken()];
    expect(types(rest)).toEqual(["TEMPLATE_TAIL", "RBRACE", "EOF"]);
    lexer.restore(beforeTail);
    const again = [lexer.nextToken(), lexer.nextToken(), lexer.nextToken()];
    expect(again).toEqual(rest);
  });

  it("restore() drops frames opened after the snapshot", () => {
    const lexer = new GrammarLexer("x `a${ }` }", templateGrammar());
    const start = lexer.snapshot();
    expect(types(pullAll(lexer))).toEqual(["NAME", "TEMPLATE_HEAD", "TEMPLATE_TAIL", "RBRACE", "EOF"]);
    lexer.restore(start);
    // Lex one token past the head in another order: the frame from the
    // first pass must not leak into the replay.
    expect(lexer.nextToken().type).toBe("NAME");
    expect(lexer.snapshot().regionFrames).toEqual([]);
  });
});
