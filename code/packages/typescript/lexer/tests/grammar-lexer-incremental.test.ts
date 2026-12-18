/**
 * Tests for F12 phase 1: one-token-at-a-time lexing
 * ==================================================
 *
 * `GrammarLexer.nextToken()`, `snapshot()` and `restore()` let a parser
 * pull tokens one at a time and, when the grammar needs a different reading
 * of the same text, rewind and lex one token in another mode.
 *
 * The properties under test, in order:
 *
 *   1. Equivalence. Calling nextToken() until EOF yields exactly the tokens
 *      tokenize() yields, for grammars with keywords, skip patterns,
 *      aliases, source info and F10 mode transitions.
 *   2. Determinism. restore(s) followed by nextToken() gives the same token
 *      as the first time, however far the lexer has moved since.
 *   3. Containment. A mode override applies to one token only; the active
 *      mode and the transitions that follow are the ones tokenize() uses.
 *   4. Deferred errors. Text that matches nothing becomes a LEX_ERROR token
 *      instead of an exception; limits still throw.
 *   5. Refusal. Features that work on the whole stream (on-token callbacks,
 *      post-tokenize hooks, indentation and layout modes) are refused
 *      rather than silently lexed differently.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { readFileSync } from "fs";
import { fileURLToPath } from "url";
import { dirname, join } from "path";

import { parseTokenGrammar, type TokenGrammar } from "@coding-adventures/grammar-tools";

import { GrammarLexer, LEX_ERROR, type LexerSnapshot } from "../src/grammar-lexer.js";
import { LexerError } from "../src/tokenizer.js";
import type { Token } from "../src/token.js";

const GRAMMARS_DIR = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..", "..", "grammars");

function loadGrammar(...parts: string[]): TokenGrammar {
  return parseTokenGrammar(readFileSync(join(GRAMMARS_DIR, ...parts), "utf-8"));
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

/**
 * A tiny grammar with the classic ambiguity: is `/` the start of a regular
 * expression or a division? The default mode guesses "regex"; the `div`
 * mode reads `/` as SLASH. A NAME switches to div (as in ECMAScript), and
 * an EQUALS switches back.
 */
function slashGrammar(withTransitions: boolean): TokenGrammar {
  const lines = [
    "NAME = /[A-Za-z_][A-Za-z0-9_]*/",
    "NUMBER = /[0-9]+/",
    "REGEX = /\\/[^\\/\\n]+\\//",
    "SLASH = /\\//",
    "EQUALS = /=/",
    "skip:",
    "  WS = /[ \\t]+/",
    "group div:",
    "  SLASH = /\\//",
  ];
  if (withTransitions) {
    lines.push("transitions:", "  on NAME -> set-mode div", "  on EQUALS -> set-mode default");
  }
  return parseTokenGrammar(lines.join("\n"));
}

describe("nextToken() reproduces tokenize()", () => {
  const cases: Array<[string, () => TokenGrammar, string[]]> = [
    ["python", () => loadGrammar("python", "python.tokens"), [
      "x = 1 + 2\n",
      "def f(a, b):\n    return a * b\n",
      "s = \"hi\"\nprint(s)\n",
      "",
    ]],
    ["ruby", () => loadGrammar("ruby", "ruby.tokens"), [
      "def greet(name)\n  puts \"hi #{name}\"\nend\n",
      "x = foo(1, 2) + y * 3",
    ]],
    ["es2025 (F10 modes)", () => loadGrammar("ecmascript", "es2025.tokens"), [
      "const r = a / b / c;",
      "x = /ab+c/g.test(s);",
      "const t = `a${b}c` / 2;\nreturn t;",
      "if (x) /re/.exec(y); else z = w / 3;",
      "obj.this / 2; class A { #p = 1; m() { return this.#p / 2; } }",
    ]],
    ["slash toy", () => slashGrammar(true), ["a / b / c", "x = /b/ / 2", "= /b/"]],
  ];

  for (const [name, grammar, sources] of cases) {
    for (const source of sources) {
      for (const preserveSourceInfo of [false, true]) {
        it(`${name}: ${JSON.stringify(source)} (preserveSourceInfo=${preserveSourceInfo})`, () => {
          const g = grammar();
          const whole = new GrammarLexer(source, g, { preserveSourceInfo }).tokenize();
          const pulled = pullAll(new GrammarLexer(source, g, { preserveSourceInfo }));
          expect(pulled).toEqual(whole);
        });
      }
    }
  }

  it("refuses tokenize() once one-at-a-time lexing has started", () => {
    const lexer = new GrammarLexer("a b", slashGrammar(false));
    lexer.nextToken();
    expect(() => lexer.tokenize()).toThrow(/already lexing one token at a time/);
  });

  it("refuses one-at-a-time lexing once tokenize() has run", () => {
    const lexer = new GrammarLexer("a b", slashGrammar(false));
    lexer.tokenize();
    expect(() => lexer.nextToken()).toThrow(/already ran tokenize/);
    expect(() => lexer.snapshot()).toThrow(/already ran tokenize/);
  });

  it("leaves the lexer unstarted when a pre-tokenize hook throws", () => {
    const lexer = new GrammarLexer("a", slashGrammar(false));
    let fail = true;
    lexer.addPreTokenize((s) => `${s} b`);
    lexer.addPreTokenize((s) => {
      if (fail) throw new TypeError("hook failed");
      return s;
    });
    expect(() => lexer.nextToken()).toThrow(TypeError);
    fail = false;
    // The first hook's output was not kept, so it applies exactly once.
    expect(pullAll(lexer).map((t) => t.value)).toEqual(["a", "b", ""]);
  });

  it("keeps returning EOF after the end", () => {
    const lexer = new GrammarLexer("a", slashGrammar(false));
    expect(lexer.nextToken().type).toBe("NAME");
    expect(lexer.nextToken().type).toBe("EOF");
    expect(lexer.nextToken().type).toBe("EOF");
  });

  it("emits NEWLINE tokens and default whitespace without skip patterns", () => {
    const grammar = parseTokenGrammar("NAME = /[a-z]+/");
    const source = "a \t b\r\nc";
    expect(pullAll(new GrammarLexer(source, grammar)))
      .toEqual(new GrammarLexer(source, grammar).tokenize());
  });

  it("applies pre-tokenize hooks exactly once", () => {
    let calls = 0;
    const lexer = new GrammarLexer("a", slashGrammar(false));
    lexer.addPreTokenize((s) => {
      calls += 1;
      return `${s} b`;
    });
    const s = lexer.snapshot();
    expect(lexer.nextToken().value).toBe("a");
    lexer.restore(s);
    expect(pullAll(lexer).map((t) => t.value)).toEqual(["a", "b", ""]);
    expect(calls).toBe(1);
  });
});

describe("snapshot() and restore()", () => {
  it("re-lexing from a snapshot gives the same tokens", () => {
    const grammar = loadGrammar("ecmascript", "es2025.tokens");
    const source = "const t = `a${b}c` / 2; x = /re/g;";
    const lexer = new GrammarLexer(source, grammar, { preserveSourceInfo: true });
    const snaps: LexerSnapshot[] = [];
    const first: Token[] = [];
    for (;;) {
      snaps.push(lexer.snapshot());
      const token = lexer.nextToken();
      first.push(token);
      if (token.type === "EOF") break;
    }
    expect(first.some((t) => t.type === LEX_ERROR)).toBe(false);
    expect(first.map((t) => t.type)).toContain("TEMPLATE_TAIL");
    expect(first.map((t) => t.type)).toContain("REGEX");
    // Rewind to every recorded point, from the last back to the first.
    for (let i = snaps.length - 1; i >= 0; i--) {
      lexer.restore(snaps[i]);
      expect(pullAll(lexer)).toEqual(first.slice(i));
    }
  });

  it("reports the characters consumed through offset()", () => {
    const grammar = loadGrammar("ecmascript", "es2025.tokens");
    const lexer = new GrammarLexer("a  /* c */ b", grammar);
    expect(lexer.offset()).toBe(0);
    const start = lexer.snapshot();
    expect(lexer.nextToken().value).toBe("a");
    expect(lexer.offset()).toBe(1);
    // The next token's leading trivia counts toward it.
    expect(lexer.nextToken().value).toBe("b");
    expect(lexer.offset()).toBe(12);
    expect(lexer.nextToken().type).toBe("EOF");
    expect(lexer.offset()).toBe(12);
    lexer.restore(start);
    expect(lexer.offset()).toBe(0);
  });

  it("is immutable and unaffected by later lexing", () => {
    const lexer = new GrammarLexer("a / b", slashGrammar(true));
    const s = lexer.snapshot();
    expect(Object.isFrozen(s)).toBe(true);
    expect(Object.isFrozen(s.groupStack)).toBe(true);
    expect(Object.isFrozen(s.bracketDepths)).toBe(true);
    expect(Object.isFrozen(s.pendingTrivia)).toBe(true);
    pullAll(lexer);
    expect(s.pos).toBe(0);
    expect(s.groupStack).toEqual(["default"]);
    expect(s.lastEmittedToken).toBeNull();
  });

  it("restores the active mode the transitions set", () => {
    const lexer = new GrammarLexer("a / b", slashGrammar(true));
    lexer.nextToken(); // NAME a -> set-mode div
    const afterName = lexer.snapshot();
    expect(afterName.groupStack).toEqual(["div"]);
    expect(lexer.nextToken().type).toBe("SLASH");
    lexer.restore(afterName);
    expect(lexer.activeGroup()).toBe("div");
    expect(lexer.nextToken().type).toBe("SLASH");
  });

  it("restores brackets, trivia and token indexes", () => {
    const grammar = parseTokenGrammar([
      "NAME = /[a-z]+/",
      "LPAREN = /\\(/",
      "RPAREN = /\\)/",
      "skip:",
      "  WS = /[ ]+/",
    ].join("\n"));
    const lexer = new GrammarLexer("( a  b )", grammar, { preserveSourceInfo: true });
    lexer.nextToken(); // (
    lexer.nextToken(); // a
    const s = lexer.snapshot();
    expect(s.bracketDepths.paren).toBe(1);
    const b1 = lexer.nextToken();
    expect(b1.leadingTrivia?.map((t) => t.value)).toEqual(["  "]);
    lexer.nextToken(); // )
    expect(lexer.bracketDepth("paren")).toBe(0);
    lexer.restore(s);
    expect(lexer.bracketDepth("paren")).toBe(1);
    const b2 = lexer.nextToken();
    expect(b2).toEqual(b1);
    expect(b2.tokenIndex).toBe(2);
  });

  it("refuses any snapshot it did not issue", () => {
    // Negative controls: each forged field would otherwise hang the lexer
    // (a NaN position never advances) or lift the cap (a NaN count never
    // reaches maxTokens). Copies, hand-built objects and another lexer's
    // snapshots are all refused before any field is read.
    const lexer = new GrammarLexer(" abc", slashGrammar(false), { maxTokens: 10 });
    const s = lexer.snapshot();
    const notIssued = /not issued by this lexer/;
    expect(() => lexer.restore({ ...s })).toThrow(notIssued);
    expect(() => lexer.restore({ ...s, pos: Number.NaN })).toThrow(notIssued);
    expect(() => lexer.restore({ ...s, emittedCount: Number.NaN })).toThrow(notIssued);
    expect(() => lexer.restore({ ...s, pos: 0.5 })).toThrow(notIssued);
    const other = new GrammarLexer(" abc", slashGrammar(false));
    expect(() => lexer.restore(other.snapshot())).toThrow(notIssued);
    // The genuine one still works.
    lexer.nextToken();
    lexer.restore(s);
    expect(lexer.nextToken()).toMatchObject({ type: "NAME", value: "abc" });
  });
});

describe("nextToken(mode) overrides one token", () => {
  it("lexes `/` as division only when asked", () => {
    // Without transitions the default guess is REGEX for `/ b /`.
    const guess = pullAll(new GrammarLexer("a / b / c", slashGrammar(false)));
    expect(guess.map((t) => t.type)).toEqual(["NAME", "REGEX", "NAME", "EOF"]);

    const lexer = new GrammarLexer("a / b / c", slashGrammar(false));
    expect(lexer.nextToken().type).toBe("NAME");
    const s = lexer.snapshot();
    expect(lexer.nextToken().type).toBe("REGEX");
    lexer.restore(s);
    expect(lexer.nextToken("div")).toMatchObject({ type: "SLASH", value: "/" });
    // The override did not leak: the active mode is still default.
    expect(lexer.activeGroup()).toBe("default");
    expect(lexer.nextToken()).toMatchObject({ type: "NAME", value: "b" });
  });

  it("runs the transitions after an overridden token as usual", () => {
    const lexer = new GrammarLexer("= /x/ = y", slashGrammar(true));
    expect(lexer.nextToken().type).toBe("EQUALS");
    // Force the default-mode reading even though nothing needs it; the
    // following EQUALS then sets mode default as tokenize() would.
    expect(lexer.nextToken("default").type).toBe("REGEX");
    expect(lexer.nextToken().type).toBe("EQUALS");
    expect(lexer.activeGroup()).toBe("default");
    expect(lexer.nextToken().type).toBe("NAME");
    expect(lexer.activeGroup()).toBe("div");
  });

  it("throws on a mode the grammar does not define", () => {
    const lexer = new GrammarLexer("a", slashGrammar(false));
    expect(() => lexer.nextToken("nope")).toThrow(/unknown lexer mode "nope"/);
    // Names inherited from Object.prototype are not modes either.
    expect(() => lexer.nextToken("toString")).toThrow(/unknown lexer mode/);
    expect(() => lexer.nextToken("__proto__")).toThrow(/unknown lexer mode/);
  });
});

describe("deferred lexing errors", () => {
  it("turns an unmatched character into a LEX_ERROR token and goes on", () => {
    const lexer = new GrammarLexer("a @ b", slashGrammar(false), { preserveSourceInfo: true });
    const tokens = pullAll(lexer);
    expect(tokens.map((t) => [t.type, t.value])).toEqual([
      ["NAME", "a"], [LEX_ERROR, "@"], ["NAME", "b"], ["EOF", ""],
    ]);
    expect(tokens[1]).toMatchObject({ line: 1, column: 3, startOffset: 2, endOffset: 3 });
    // tokenize() still throws on the same text.
    expect(() => new GrammarLexer("a @ b", slashGrammar(false)).tokenize()).toThrow(LexerError);
  });

  it("takes a whole code point, not half a surrogate pair", () => {
    const tokens = pullAll(new GrammarLexer("a\u{1F600}b", slashGrammar(false)));
    expect(tokens.map((t) => [t.type, t.value])).toEqual([
      ["NAME", "a"], [LEX_ERROR, "\u{1F600}"], ["NAME", "b"], ["EOF", ""],
    ]);
  });

  it("reports a reserved word as LEX_ERROR instead of throwing", () => {
    const grammar = parseTokenGrammar([
      "NAME = /[a-z]+/",
      "skip:",
      "  WS = /[ ]+/",
      "reserved:",
      "  class",
    ].join("\n"));
    const lexer = new GrammarLexer("class x", grammar);
    // The whole word is one error token, so "lass" never reads as a NAME.
    expect(lexer.nextToken()).toMatchObject({ type: LEX_ERROR, value: "class" });
    expect(lexer.nextToken()).toMatchObject({ type: "NAME", value: "x" });
    expect(() => new GrammarLexer("class", grammar).tokenize()).toThrow(LexerError);
  });

  it("rethrows errors that are not lexing errors", () => {
    const lexer = new GrammarLexer("a", slashGrammar(false));
    lexer.addPreTokenize(() => {
      throw new TypeError("hook failed");
    });
    expect(() => lexer.nextToken()).toThrow(TypeError);
  });
});

describe("empty matches", () => {
  it("ignores a skip pattern's empty match instead of looping forever", () => {
    // Negative control for a hang: `[ ]*` matches "" before every token.
    const grammar = parseTokenGrammar(["NAME = /[a-z]+/", "skip:", "  WS = /[ ]*/"].join("\n"));
    expect(pullAll(new GrammarLexer("ab cd", grammar)).map((t) => t.value))
      .toEqual(["ab", "cd", ""]);
    expect(new GrammarLexer("ab cd", grammar).tokenize().map((t) => t.value))
      .toEqual(["ab", "cd", ""]);
  });
});

describe("limits", () => {
  it("throws when more than maxTokens tokens are pulled", () => {
    const lexer = new GrammarLexer("a b c", slashGrammar(false), { maxTokens: 3 });
    lexer.nextToken();
    lexer.nextToken();
    lexer.nextToken();
    expect(() => lexer.nextToken()).toThrow(/token count exceeds 3-token limit/i);
  });

  it("counts from the snapshot, so re-lexing does not use up the cap", () => {
    const lexer = new GrammarLexer("a b", slashGrammar(false), { maxTokens: 3 });
    const s = lexer.snapshot();
    for (let i = 0; i < 10; i++) {
      lexer.restore(s);
      expect(pullAll(lexer)).toHaveLength(3);
    }
  });
});

describe("whole-stream features are refused", () => {
  const refusal = /support the standard lexer only/;

  it("refuses an on-token callback", () => {
    const lexer = new GrammarLexer("a", slashGrammar(false));
    lexer.setOnToken(() => {});
    expect(() => lexer.nextToken()).toThrow(refusal);
    expect(() => lexer.snapshot()).toThrow(refusal);
  });

  it("refuses post-tokenize hooks", () => {
    const lexer = new GrammarLexer("a", slashGrammar(false));
    lexer.addPostTokenize((tokens) => tokens);
    expect(() => lexer.nextToken()).toThrow(refusal);
  });

  it("refuses indentation mode", () => {
    const lexer = new GrammarLexer("x\n", loadGrammar("python", "python.tokens"));
    // python.tokens is not in indentation mode; build one that is.
    const indented = parseTokenGrammar(["mode: indentation", "NAME = /[a-z]+/"].join("\n"));
    expect(() => new GrammarLexer("x\n", indented).nextToken()).toThrow(refusal);
    expect(lexer.nextToken().type).toBe("NAME");
  });

  it("refuses layout mode", () => {
    const layout = parseTokenGrammar(["mode: layout", "NAME = /[a-z]+/"].join("\n"));
    const lexer = new GrammarLexer("x", layout);
    expect(() => lexer.snapshot()).toThrow(refusal);
    expect(() => lexer.nextToken()).toThrow(refusal);
  });
});
