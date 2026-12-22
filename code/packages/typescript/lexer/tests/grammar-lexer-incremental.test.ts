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
 *      instead of an exception, and that token ends the stream: EOF follows
 *      until a restore(). Limits still throw.
 *   5. Bounded cost. Pulling past an error is linear, not quadratic, and a
 *      snapshot shares the group stack instead of copying it.
 *   6. Refusal. Features that work on the whole stream (on-token callbacks,
 *      post-tokenize hooks, indentation and layout modes) are refused
 *      rather than silently lexed differently.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { readFileSync } from "fs";
import { fileURLToPath } from "url";
import { dirname, join } from "path";

import { parseTokenGrammar, type TokenGrammar } from "@coding-adventures/grammar-tools";

import {
  GrammarLexer,
  LEX_ERROR,
  snapshotGroupStackNode,
  type LexerSnapshot,
} from "../src/grammar-lexer.js";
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
    // Nor one built with the snapshot class's own constructor, which any
    // holder of a snapshot can reach through `.constructor`.
    const SnapshotClass = s.constructor as new (
      fields: Omit<LexerSnapshot, "groupStack">,
      stack: unknown,
    ) => LexerSnapshot;
    const forged = new SnapshotClass({ ...s, pos: Number.NaN }, snapshotGroupStackNode(s));
    expect(snapshotGroupStackNode(forged)).toBe(snapshotGroupStackNode(s));
    expect(() => lexer.restore(forged)).toThrow(notIssued);
    // A plain object has no shared stack node.
    expect(snapshotGroupStackNode({ ...s, groupStack: ["default"] })).toBeUndefined();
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
  it("turns an unmatched character into a LEX_ERROR token that ends the stream", () => {
    const lexer = new GrammarLexer("a @ b", slashGrammar(false), { preserveSourceInfo: true });
    const tokens = pullAll(lexer);
    // `b` is never lexed: nothing after a LEX_ERROR is reachable without a
    // restore(), so EOF comes right after it.
    expect(tokens.map((t) => [t.type, t.value])).toEqual([
      ["NAME", "a"], [LEX_ERROR, "@"], ["EOF", ""],
    ]);
    expect(tokens[1]).toMatchObject({ line: 1, column: 3, startOffset: 2, endOffset: 3 });
    // The EOF sits just after the LEX_ERROR, not at the end of the source.
    expect(tokens[2]).toMatchObject({ line: 1, column: 4, startOffset: 3, endOffset: 3 });
    // tokenize() still throws on the same text.
    expect(() => new GrammarLexer("a @ b", slashGrammar(false)).tokenize()).toThrow(LexerError);
  });

  it("takes a whole code point, not half a surrogate pair", () => {
    const tokens = pullAll(new GrammarLexer("a\u{1F600}b", slashGrammar(false), {
      preserveSourceInfo: true,
    }));
    expect(tokens.map((t) => [t.type, t.value])).toEqual([
      ["NAME", "a"], [LEX_ERROR, "\u{1F600}"], ["EOF", ""],
    ]);
    // Both halves of the pair were consumed: the EOF starts after them.
    expect(tokens[2]).toMatchObject({ startOffset: 3, endOffset: 3 });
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
    // The whole word is one error token, so "lass" never reads as a NAME;
    // it ends the stream like any other LEX_ERROR.
    expect(lexer.nextToken()).toMatchObject({ type: LEX_ERROR, value: "class" });
    expect(lexer.nextToken()).toMatchObject({ type: "EOF", line: 1, column: 6 });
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

/**
 * A grammar where `@` lexes only in the `at` group, so the default reading
 * of `a @ b` hits a LEX_ERROR and the `at` reading does not.
 */
function atGrammar(): TokenGrammar {
  return parseTokenGrammar([
    "NAME = /[a-z]+/",
    "skip:",
    "  WS = /[ ]+/",
    "group at:",
    "  AT = /@/",
  ].join("\n"));
}

describe("a LEX_ERROR ends the stream", () => {
  it("returns the same EOF on every later call, with no mode or with one", () => {
    const lexer = new GrammarLexer("a @ b", atGrammar());
    expect(lexer.nextToken()).toMatchObject({ type: "NAME", value: "a" });
    expect(lexer.nextToken()).toMatchObject({ type: LEX_ERROR, value: "@" });
    const eof = { type: "EOF", value: "", line: 1, column: 4 };
    for (let i = 0; i < 3; i++) {
      expect(lexer.nextToken()).toEqual(eof);
      // Even a mode in which the rest of the source would lex.
      expect(lexer.nextToken("at")).toEqual(eof);
      expect(lexer.nextToken("default")).toEqual(eof);
    }
  });

  it("still refuses an unknown mode first", () => {
    const lexer = new GrammarLexer("@", atGrammar());
    expect(lexer.nextToken().type).toBe(LEX_ERROR);
    expect(() => lexer.nextToken("nope")).toThrow(/unknown lexer mode "nope"/);
    expect(lexer.nextToken().type).toBe("EOF");
  });

  it("records the stopped state in snapshots", () => {
    const lexer = new GrammarLexer("a @ b", atGrammar(), { preserveSourceInfo: true });
    const start = lexer.snapshot();
    lexer.nextToken(); // NAME a
    const beforeError = lexer.snapshot();
    expect(lexer.nextToken().type).toBe(LEX_ERROR);
    const afterError = lexer.snapshot();
    expect(start.stoppedAtLexError).toBe(false);
    expect(beforeError.stoppedAtLexError).toBe(false);
    expect(afterError.stoppedAtLexError).toBe(true);
    // The position is just after the `@`: nothing was scanned past it.
    expect(afterError.pos).toBe(3);
    lexer.nextToken(); // EOF
    expect(lexer.snapshot().pos).toBe(3);
  });

  it("lexes on normally after restoring a snapshot from before the error", () => {
    const lexer = new GrammarLexer("a @ b", atGrammar(), { preserveSourceInfo: true });
    lexer.nextToken(); // NAME a
    const beforeError = lexer.snapshot();
    expect(lexer.nextToken().type).toBe(LEX_ERROR);
    expect(lexer.nextToken().type).toBe("EOF");

    // In another mode: `@` now lexes, and the stream goes on to `b`.
    lexer.restore(beforeError);
    const viaAt = [lexer.nextToken("at"), ...pullAll(lexer)];
    expect(viaAt.map((t) => [t.type, t.value])).toEqual([
      ["AT", "@"], ["NAME", "b"], ["EOF", ""],
    ]);
    expect(viaAt[2]).toMatchObject({ startOffset: 5, tokenIndex: 3 });

    // In the same mode: the same LEX_ERROR, then EOF again.
    lexer.restore(beforeError);
    expect(pullAll(lexer).map((t) => t.type)).toEqual([LEX_ERROR, "EOF"]);
  });

  it("re-lexes from the start, error and all, after restoring the first snapshot", () => {
    const lexer = new GrammarLexer("a @ b", atGrammar());
    const start = lexer.snapshot();
    const first = pullAll(lexer);
    lexer.restore(start);
    expect(pullAll(lexer)).toEqual(first);
  });

  it("returns EOF again after restoring a snapshot from after the error", () => {
    const lexer = new GrammarLexer("a @ b", atGrammar());
    lexer.nextToken(); // NAME a
    const beforeError = lexer.snapshot();
    lexer.nextToken(); // LEX_ERROR
    const afterError = lexer.snapshot();
    // Go back before the error and take the good path, then return.
    lexer.restore(beforeError);
    expect(lexer.nextToken("at").type).toBe("AT");
    expect(lexer.nextToken().type).toBe("NAME");
    lexer.restore(afterError);
    expect(lexer.nextToken()).toMatchObject({ type: "EOF", column: 4 });
    expect(lexer.nextToken("at")).toMatchObject({ type: "EOF", column: 4 });
  });

  it("counts the EOFs after an error toward maxTokens, like EOFs at the end", () => {
    const lexer = new GrammarLexer("@ a", atGrammar(), { maxTokens: 3 });
    expect(lexer.nextToken().type).toBe(LEX_ERROR);
    expect(lexer.nextToken().type).toBe("EOF");
    expect(lexer.nextToken().type).toBe("EOF");
    expect(() => lexer.nextToken()).toThrow(/token count exceeds 3-token limit/i);
  });

  it("pulls an unterminated-string flood to EOF in linear time (es2025)", () => {
    // `'\'\'\…`: at every quote, STRING_SQ (`'([^'\\]|\\.)*'`) scans to the end
    // of the source before failing, because `\'` reads as an escaped quote.
    // If lexing went on after each LEX_ERROR (one character), pulling to
    // EOF would rescan the rest of the source at each of the 102,400
    // quotes: O(n²), about 15 s here before the fix. Stopping at the first
    // LEX_ERROR makes it one failed scan: about 2 ms.
    const grammar = loadGrammar("ecmascript", "es2025.tokens");
    const source = "'\\".repeat(102_400);
    expect(source.length).toBeGreaterThanOrEqual(200 * 1024);
    const lexer = new GrammarLexer(source, grammar);
    const started = performance.now();
    const tokens = pullAll(lexer);
    for (let i = 0; i < 1000; i++) lexer.nextToken();
    const elapsedMs = performance.now() - started;
    // A wide margin (about 500× the measured time) for slow CI machines;
    // the quadratic version misses it by more than an order of magnitude.
    expect(elapsedMs).toBeLessThan(1000);
    expect(tokens.map((t) => [t.type, t.value])).toEqual([[LEX_ERROR, "'"], ["EOF", ""]]);
  });
});

describe("snapshots share the group stack", () => {
  /**
   * `(` pushes the `inner` group and `)` pops it, so `((( a )))` nests the
   * group stack three deep.
   */
  function nestingGrammar(): TokenGrammar {
    const tokens = ["NAME = /[a-z]+/", "LPAREN = /\\(/", "RPAREN = /\\)/"];
    return parseTokenGrammar([
      ...tokens,
      "skip:",
      "  WS = /[ ]+/",
      "group inner:",
      ...tokens.map((line) => `  ${line}`),
      "transitions:",
      "  on LPAREN -> push inner",
      "  on RPAREN -> pop",
    ].join("\n"));
  }

  it("shares nodes across 1,000 snapshots at depth 201 instead of copying", () => {
    const depth = 200;
    const names = 1000;
    const source = "(".repeat(depth) + " a".repeat(names) + " " + ")".repeat(depth);
    const lexer = new GrammarLexer(source, nestingGrammar());
    const snaps: LexerSnapshot[] = [];
    const tokens: Token[] = [];
    for (;;) {
      snaps.push(lexer.snapshot());
      const token = lexer.nextToken();
      tokens.push(token);
      if (token.type === "EOF") break;
    }
    // depth `(`, names NAMEs, depth `)`, EOF; one snapshot before each.
    expect(tokens).toHaveLength(2 * depth + names + 1);
    const node = (i: number) => snapshotGroupStackNode(snaps[i]);

    // Going in: each push puts one new node on top of the previous stack.
    for (let i = 0; i < depth; i++) {
      expect(node(i + 1)?.below).toBe(node(i));
      expect(node(i + 1)?.length).toBe(i + 2);
    }
    // Inside: every snapshot before a NAME, and the one before the first
    // `)`, holds the very same node. An array copy would make 1,001.
    for (let k = 1; k <= names; k++) {
      expect(node(depth + k)).toBe(node(depth));
    }
    // Coming out: each pop hands back the node from the way in.
    const firstClose = depth + names;
    for (let j = 1; j <= depth; j++) {
      expect(node(firstClose + j)).toBe(node(depth - j));
    }
    // So the 1,401 snapshots hold just 201 distinct nodes, one per depth.
    expect(new Set(snaps.map(snapshotGroupStackNode)).size).toBe(depth + 1);
    expect(lexer.groupStackDepth()).toBe(1);

    // The public view is still the whole stack, bottom first, and frozen.
    const inside = snaps[depth + names / 2];
    expect(inside.groupStack).toHaveLength(depth + 1);
    expect(inside.groupStack[0]).toBe("default");
    expect(inside.groupStack[depth]).toBe("inner");
    expect(Object.isFrozen(inside.groupStack)).toBe(true);
    // Built once, then cached.
    expect(inside.groupStack).toBe(inside.groupStack);

    // And a shared node restores like a copied one did.
    lexer.restore(inside);
    expect(lexer.groupStackDepth()).toBe(depth + 1);
    expect(lexer.activeGroup()).toBe("inner");
    expect(pullAll(lexer)).toEqual(tokens.slice(depth + names / 2));
  });

  it("keeps the floor when a pop finds nothing left to pop", () => {
    // `)` pops; at depth 1 the start mode is the floor and stays.
    const source = ") a ( b ) ) c";
    const pulled = pullAll(new GrammarLexer(source, nestingGrammar()));
    expect(pulled.map((t) => t.value)).toEqual([")", "a", "(", "b", ")", ")", "c", ""]);
    expect(pulled).toEqual(new GrammarLexer(source, nestingGrammar()).tokenize());
    const lexer = new GrammarLexer(source, nestingGrammar());
    lexer.nextToken();
    expect(lexer.groupStackDepth()).toBe(1);
    expect(lexer.activeGroup()).toBe("default");
  });

  it("never lets later lexing change a shared node", () => {
    const lexer = new GrammarLexer("(( a ) b )", nestingGrammar());
    lexer.nextToken(); // (
    lexer.nextToken(); // (
    const deep = lexer.snapshot();
    const before = snapshotGroupStackNode(deep);
    pullAll(lexer);
    expect(lexer.groupStackDepth()).toBe(1);
    expect(snapshotGroupStackNode(deep)).toBe(before);
    expect(deep.groupStack).toEqual(["default", "inner", "inner"]);
    expect(Object.isFrozen(before)).toBe(true);
  });

  it("shares one empty trivia list between snapshots", () => {
    const lexer = new GrammarLexer("a  b", slashGrammar(false), { preserveSourceInfo: true });
    const s1 = lexer.snapshot();
    lexer.nextToken();
    const s2 = lexer.snapshot();
    expect(s1.pendingTrivia).toHaveLength(0);
    expect(s2.pendingTrivia).toBe(s1.pendingTrivia);
  });

  it("copies trivia left pending by a cap error", () => {
    // The only way to snapshot with trivia waiting: the cap throws after
    // the skip pattern ran but before the token took the trivia.
    const lexer = new GrammarLexer("a  b", slashGrammar(false), {
      preserveSourceInfo: true,
      maxTokens: 1,
    });
    lexer.nextToken();
    expect(() => lexer.nextToken()).toThrow(/token count exceeds 1-token limit/i);
    const s = lexer.snapshot();
    expect(s.pendingTrivia.map((t) => t.value)).toEqual(["  "]);
    expect(Object.isFrozen(s.pendingTrivia)).toBe(true);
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

describe("claim()", () => {
  it("succeeds once, and changes nothing about lexing", () => {
    const lexer = new GrammarLexer("a b", slashGrammar(false));
    expect(lexer.claim()).toBe(true);
    expect(lexer.claim()).toBe(false);
    expect(lexer.claim()).toBe(false);
    expect(lexer.offset()).toBe(0);
    expect(pullAll(lexer)).toEqual(new GrammarLexer("a b", slashGrammar(false)).tokenize());
  });
});
