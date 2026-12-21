/**
 * Tests for the GrammarParser depth limits.
 *
 * Why this file exists
 * ====================
 *
 * GrammarParser is recursive descent: every rule it enters is a JavaScript
 * call. How deep those calls go is chosen by the input, so a few kilobytes
 * of `((((((...` used to exhaust the JavaScript stack and surface as
 * `RangeError: Maximum call stack size exceeded`. The limits turn that into
 * an ordinary `GrammarParseError` (`depthExceeded: true`) long before the
 * stack runs out, and make it fatal for the whole parse.
 *
 * There are two limits, and the parser refuses at whichever comes first:
 *
 *   - `maxRuleDepth` open rules (default `DEFAULT_MAX_RULE_DEPTH`, 256),
 *     which also caps the height of the tree;
 *   - `maxRuleDepth * FRAMES_PER_RULE` of the parser's own stack frames
 *     (1,536), which is what actually bounds the stack, because the frames
 *     a rule level costs depend on how the grammar is written.
 *
 * Most tests use two toy grammars where each nesting level costs exactly
 * one rule and 7 frames, so "at the limit" and "one past it" are exact:
 *
 *     expr = LPAREN expr RPAREN | NUMBER ;           ( ( ( 1 ) ) )
 *     expr = TEMPLATE_HEAD expr TEMPLATE_TAIL | NAME ;  `${ `${ x }` }`
 *
 * With d levels of nesting, d + 1 rules are open at the innermost `expr`.
 * At 7 frames per rule the frame limit binds first, so the rule-limit tests
 * lift the frame limit to see the rule limit alone.
 *
 * Every property comes with its control:
 *
 *   - a positive control well under the limit;
 *   - a negative control that removes the limit and shows the same input
 *     really does overflow the stack (so the limit is what saves us);
 *   - a measurement, for the grammars that cost the most stack per frame
 *     and per rule, that the default leaves at least four times headroom
 *     below the real overflow.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { readFileSync } from "fs";
import { dirname, join } from "path";
import { fileURLToPath } from "url";

import { parseParserGrammar, parseTokenGrammar, type ParserGrammar } from "@coding-adventures/grammar-tools";
import { GrammarLexer, grammarTokenize, type Token } from "@coding-adventures/lexer";

import {
  DEFAULT_MAX_RULE_DEPTH,
  DEPTH_EXCEEDED_MESSAGE,
  FRAMES_PER_RULE,
  GrammarParseError,
  GrammarParser,
  collectTokens,
  type ASTNode,
} from "../src/index.js";

const GRAMMARS = join(dirname(fileURLToPath(import.meta.url)), "..", "..", "..", "..", "grammars");

// =============================================================================
// FIXTURES
// =============================================================================

const PARENS = parseParserGrammar("expr = LPAREN expr RPAREN | NUMBER ;");
const TEMPLATES = parseParserGrammar("expr = TEMPLATE_HEAD expr TEMPLATE_TAIL | NAME ;");

function tok(type: string, value: string, column: number): Token {
  return { type, value, line: 1, column };
}

/** `d` nested parentheses around `1`, as a token array ending in EOF. */
function nestedParens(d: number): Token[] {
  const tokens: Token[] = [];
  for (let i = 0; i < d; i++) tokens.push(tok("LPAREN", "(", i + 1));
  tokens.push(tok("NUMBER", "1", d + 1));
  for (let i = 0; i < d; i++) tokens.push(tok("RPAREN", ")", d + 2 + i));
  tokens.push(tok("EOF", "", 2 * d + 2));
  return tokens;
}

/** `d` nested template substitutions around `x`: `${`${x}`}` ... */
function nestedTemplates(d: number): Token[] {
  const tokens: Token[] = [];
  for (let i = 0; i < d; i++) tokens.push(tok("TEMPLATE_HEAD", "`${", 3 * i + 1));
  tokens.push(tok("NAME", "x", 3 * d + 1));
  for (let i = 0; i < d; i++) tokens.push(tok("TEMPLATE_TAIL", "}`", 3 * d + 2 + 2 * i));
  tokens.push(tok("EOF", "", 5 * d + 2));
  return tokens;
}

/** How many `expr` nodes deep the tree goes: d + 1 for d levels. */
function exprDepth(ast: ASTNode): number {
  let depth = 0;
  let node: ASTNode | undefined = ast;
  while (node !== undefined) {
    depth += 1;
    node = node.children.find((c): c is ASTNode => "ruleName" in c);
  }
  return depth;
}

/** The parser's private depth state, which only a test reaches into. */
interface DepthState {
  maxRuleDepth: number;
  maxFrameDepth: number;
  ruleDepth: number;
  frameDepth: number;
}
const depthState = (parser: GrammarParser): DepthState => parser as unknown as DepthState;

/**
 * Remove both limits, for the negative controls and the measurement. The
 * fields are private and the constructor refuses to raise them, so only a
 * test that reaches inside can do this; production code cannot ask for it.
 */
function withoutLimit(parser: GrammarParser): GrammarParser {
  depthState(parser).maxRuleDepth = Infinity;
  depthState(parser).maxFrameDepth = Infinity;
  return parser;
}

/** Remove only the frame limit, to see the rule limit on its own. */
function withoutFrameLimit(parser: GrammarParser): GrammarParser {
  depthState(parser).maxFrameDepth = Infinity;
  return parser;
}

/**
 * Deepest PARENS / TEMPLATES nesting the frame limit admits for a given
 * `maxRuleDepth`. Rule k of the nest is entered with 7(k - 1) + 1 frames
 * open (7 per level: alternation, sequence and rule reference at 2 each,
 * plus parseRule), and its sequence then tries the opening token at 7k.
 * So the innermost rule needs 7k <= maxRuleDepth * FRAMES_PER_RULE, and
 * d levels open d + 1 rules.
 */
const parensFit = (maxRuleDepth: number): number => Math.floor((maxRuleDepth * FRAMES_PER_RULE) / 7) - 1;

/** Run `fn`, return what it threw (failing the test if it did not throw). */
function thrown(fn: () => unknown): unknown {
  try {
    fn();
  } catch (e) {
    return e;
  }
  throw new Error("expected a throw");
}

function expectDepthError(e: unknown, limit: number): void {
  expect(e).toBeInstanceOf(GrammarParseError);
  expect(e instanceof RangeError).toBe(false);
  const err = e as GrammarParseError;
  expect(err.depthExceeded).toBe(true);
  expect(err.message).toContain(`${DEPTH_EXCEEDED_MESSAGE} (${limit})`);
  expect(err.token).not.toBeNull();
}

// =============================================================================
// MEASUREMENT — first, while the JIT is cold and frames are largest
// =============================================================================
//
// For each grammar: remove both limits, nest far deeper than any stack
// holds, and read how many frames the parser held when V8 gave up. That
// must be at least four times the default frame limit. Then, with the
// limits on, the same input must be the depth error, not a RangeError.
// These run first in the file so the parser's frames are the large
// unoptimized ones, the worst case.

const FRAME_LIMIT = DEFAULT_MAX_RULE_DEPTH * FRAMES_PER_RULE;

/** Overflow with the limits removed; return the frames open at overflow. */
function framesAtOverflow(parser: GrammarParser): number {
  expect(thrown(() => withoutLimit(parser).parse())).toBeInstanceOf(RangeError);
  return depthState(parser).frameDepth;
}

function expectHeadroom(make: () => GrammarParser): void {
  const frames = framesAtOverflow(make());
  expect(frames).toBeGreaterThanOrEqual(4 * FRAME_LIMIT);
  expectDepthError(thrown(() => make().parse()), DEFAULT_MAX_RULE_DEPTH);
}

/** `e = LP <w wrappers of one kind> e RP | X`, compiled form. */
function wrapperGrammar(kind: "sequence" | "separated", w: number): ParserGrammar {
  type Element = ParserGrammar["rules"][number]["body"];
  let middle: Element = { type: "rule_reference", name: "e" };
  for (let i = 0; i < w; i++) {
    middle = kind === "sequence"
      ? { type: "sequence", elements: [middle] }
      : {
        type: "separated_repetition",
        element: middle,
        separator: { type: "token_reference", name: "COMMA" },
        atLeastOne: true,
      };
  }
  return {
    version: 1,
    rules: [{
      name: "e",
      lineNumber: 1,
      body: {
        type: "alternation",
        choices: [
          {
            type: "sequence",
            elements: [{ type: "token_reference", name: "LP" }, middle, { type: "token_reference", name: "RP" }],
          },
          { type: "token_reference", name: "X" },
        ],
      },
    }],
  };
}

/** `d` levels of LP ... RP around X. */
function nestedLP(d: number): Token[] {
  const tokens: Token[] = [];
  for (let i = 0; i < d; i++) tokens.push(tok("LP", "(", i + 1));
  tokens.push(tok("X", "x", d + 1));
  for (let i = 0; i < d; i++) tokens.push(tok("RP", ")", d + 2 + i));
  tokens.push(tok("EOF", "", 2 * d + 2));
  return tokens;
}

/** Lex `source` with an in-repo grammar from code/grammars. */
function inRepo(name: string, source: string): () => GrammarParser {
  const grammar = parseParserGrammar(readFileSync(join(GRAMMARS, `${name}.grammar`), "utf-8"));
  const tokens = grammarTokenize(
    source,
    parseTokenGrammar(readFileSync(join(GRAMMARS, `${name}.tokens`), "utf-8")),
  );
  return () => new GrammarParser(tokens, grammar);
}

describe("default limit headroom", () => {
  // Separated repetition has the widest frame of the element kinds, so it
  // runs first, coldest. 20 and 40 wrappers per rule level are what the
  // rule limit alone could not survive: they overflow at 146 and 79 open
  // rules, far under 256.
  for (const kind of ["separated", "sequence"] as const) {
    for (const w of [20, 40]) {
      it(`synthetic grammar, ${w} ${kind} wrappers per rule level`, () => {
        const grammar = wrapperGrammar(kind, w);
        const tokens = nestedLP(100_000);
        expectHeadroom(() => new GrammarParser(tokens, grammar));
      });
    }
  }

  it("negative control: the rule limit alone does not stop 20 wrappers", () => {
    const parser = withoutFrameLimit(new GrammarParser(nestedLP(100_000), wrapperGrammar("sequence", 20)));
    expect(thrown(() => parser.parse())).toBeInstanceOf(RangeError);
    expect(depthState(parser).ruleDepth).toBeLessThan(DEFAULT_MAX_RULE_DEPTH);
  });

  it("synthetic left recursion: 1+(1+(1+( ... keeps finishRule on the descent path", () => {
    const grammar = parseParserGrammar(
      ["expr = expr PLUS term | term ;", "term = LP expr RP | ONE ;"].join("\n"),
    );
    const tokens: Token[] = [];
    const n = 100_000;
    for (let i = 0; i < n; i++) {
      tokens.push(tok("ONE", "1", 3 * i + 1), tok("PLUS", "+", 3 * i + 2), tok("LP", "(", 3 * i + 3));
    }
    tokens.push(tok("ONE", "1", 3 * n + 1));
    for (let i = 0; i < n; i++) tokens.push(tok("RP", ")", 3 * n + 2 + i));
    tokens.push(tok("EOF", "", 4 * n + 2));
    expectHeadroom(() => new GrammarParser(tokens, grammar));
  });

  // The in-repo grammars that spend the most frames per rule level, and the
  // simplest, measured at 256 open rules: q's `if` nesting (12.8 frames per
  // rule, the widest found), JSON arrays (7.0), csharp 7.0 (5.7) and ruby
  // (5.5) parentheses.
  const n = 30_000;
  const inRepoCases: Array<[string, string, string]> = [
    ["q `if` nesting", "q/q", "if (a) ".repeat(n) + "x;"],
    ["JSON arrays", "json/json", "[".repeat(n) + "1" + "]".repeat(n)],
    ["csharp 7.0 parentheses", "csharp/csharp7.0", "class C { int x = " + "(".repeat(n) + "1" + ")".repeat(n) + "; }"],
    ["ruby parentheses", "ruby/ruby", "x = " + "(".repeat(n) + "1" + ")".repeat(n) + "\n"],
  ];
  for (const [label, name, source] of inRepoCases) {
    it(`in-repo grammar: ${label}`, () => {
      expectHeadroom(inRepo(name, source));
    });
  }
});

// =============================================================================
// NESTED PARENTHESES AND TEMPLATES
// =============================================================================

describe("nested parentheses: the rule limit", () => {
  // The frame limit is lifted here, so the rule limit is the one that binds.
  const parser = (d: number) => withoutFrameLimit(new GrammarParser(nestedParens(d), PARENS));

  it("positive control: 10 levels, far under the limit, parse", () => {
    const ast = parser(10).parse();
    expect(exprDepth(ast)).toBe(11);
  });

  it("parse at the limit: DEFAULT_MAX_RULE_DEPTH rules open", () => {
    const d = DEFAULT_MAX_RULE_DEPTH - 1;
    const ast = parser(d).parse();
    expect(exprDepth(ast)).toBe(DEFAULT_MAX_RULE_DEPTH);
    expect(collectTokens(ast)).toHaveLength(2 * d + 1);
  });

  it("one level past the limit is a parse error, not a RangeError", () => {
    expectDepthError(thrown(() => parser(DEFAULT_MAX_RULE_DEPTH).parse()), DEFAULT_MAX_RULE_DEPTH);
  });

  it("the refusal names the token where the next rule would have opened", () => {
    // Rules 1..256 are open at tokens 0..255; the 257th would start at
    // token 256, the NUMBER.
    const e = thrown(() => parser(DEFAULT_MAX_RULE_DEPTH).parse());
    expect((e as GrammarParseError).token?.type).toBe("NUMBER");
  });

  it("100,000 levels is the same parse error", () => {
    expectDepthError(thrown(() => parser(100_000).parse()), DEFAULT_MAX_RULE_DEPTH);
  });
});

describe("nested parentheses: the frame limit", () => {
  // At 7 frames per level, the default frame limit (1,536) admits 218
  // levels: 219 rules open, 1,533 frames at the innermost token try.
  const fit = parensFit(DEFAULT_MAX_RULE_DEPTH);

  it("the arithmetic: 218 levels fit the default", () => {
    expect(fit).toBe(218);
  });

  it("parse at the limit", () => {
    const ast = new GrammarParser(nestedParens(fit), PARENS).parse();
    expect(exprDepth(ast)).toBe(fit + 1);
    expect(collectTokens(ast)).toHaveLength(2 * fit + 1);
  });

  it("one level past it is the same depth error, with fewer than 256 rules open", () => {
    const parser = new GrammarParser(nestedParens(fit + 1), PARENS);
    expectDepthError(thrown(() => parser.parse()), DEFAULT_MAX_RULE_DEPTH);
    expect(depthState(parser).ruleDepth).toBeLessThan(DEFAULT_MAX_RULE_DEPTH);
  });

  it("the frame count is back to zero after a successful parse", () => {
    const parser = new GrammarParser(nestedParens(fit), PARENS);
    parser.parse();
    expect(depthState(parser).frameDepth).toBe(0);
    expect(depthState(parser).ruleDepth).toBe(0);
  });

  it("100,000 levels is the same parse error", () => {
    const tokens = nestedParens(100_000);
    expectDepthError(thrown(() => new GrammarParser(tokens, PARENS).parse()), DEFAULT_MAX_RULE_DEPTH);
  });

  it("negative control: without the limit, 100,000 levels overflow the stack", () => {
    const parser = withoutLimit(new GrammarParser(nestedParens(100_000), PARENS));
    expect(thrown(() => parser.parse())).toBeInstanceOf(RangeError);
  });
});

describe("nested template substitutions", () => {
  it("positive control: 10 levels parse", () => {
    const ast = new GrammarParser(nestedTemplates(10), TEMPLATES).parse();
    expect(exprDepth(ast)).toBe(11);
  });

  it("parse at the limit", () => {
    const fit = parensFit(DEFAULT_MAX_RULE_DEPTH);
    const ast = new GrammarParser(nestedTemplates(fit), TEMPLATES).parse();
    expect(exprDepth(ast)).toBe(fit + 1);
  });

  it("parse at the rule limit, with the frame limit lifted", () => {
    const parser = withoutFrameLimit(new GrammarParser(nestedTemplates(DEFAULT_MAX_RULE_DEPTH - 1), TEMPLATES));
    expect(exprDepth(parser.parse())).toBe(DEFAULT_MAX_RULE_DEPTH);
  });

  it("one level past the limit is a parse error, not a RangeError", () => {
    const tokens = nestedTemplates(parensFit(DEFAULT_MAX_RULE_DEPTH) + 1);
    expectDepthError(thrown(() => new GrammarParser(tokens, TEMPLATES).parse()), DEFAULT_MAX_RULE_DEPTH);
  });

  it("negative control: without the limit, 100,000 levels overflow the stack", () => {
    const parser = withoutLimit(new GrammarParser(nestedTemplates(100_000), TEMPLATES));
    expect(thrown(() => parser.parse())).toBeInstanceOf(RangeError);
  });
});

// =============================================================================
// CONFIGURATION — lower only
// =============================================================================

describe("maxRuleDepth option", () => {
  it("lowers the rule limit", () => {
    const options = { maxRuleDepth: 8 };
    const parser = (d: number) => withoutFrameLimit(new GrammarParser(nestedParens(d), PARENS, options));
    expect(exprDepth(parser(7).parse())).toBe(8);
    expectDepthError(thrown(() => parser(8).parse()), 8);
  });

  it("lowers the frame limit with it", () => {
    // 8 rules allow 48 frames: 5 levels of PARENS (6 rules, 42 frames).
    const options = { maxRuleDepth: 8 };
    expect(parensFit(8)).toBe(5);
    expect(exprDepth(new GrammarParser(nestedParens(5), PARENS, options).parse())).toBe(6);
    expectDepthError(thrown(() => new GrammarParser(nestedParens(6), PARENS, options).parse()), 8);
  });

  it("accepts the default itself", () => {
    const fit = parensFit(DEFAULT_MAX_RULE_DEPTH);
    const parser = new GrammarParser(nestedParens(fit), PARENS, { maxRuleDepth: DEFAULT_MAX_RULE_DEPTH });
    expect(exprDepth(parser.parse())).toBe(fit + 1);
  });

  it("refuses to raise the limit, or a value that is not a positive whole number", () => {
    for (const bad of [DEFAULT_MAX_RULE_DEPTH + 1, Infinity, 0, -1, 1.5, Number.NaN]) {
      expect(() => new GrammarParser(nestedParens(1), PARENS, { maxRuleDepth: bad })).toThrow(
        /maxRuleDepth must be a whole number from 1 to/,
      );
    }
  });

  it("applies to a parser built withLexer", () => {
    const tokens = parseTokenGrammar(["LPAREN = /\\(/", "RPAREN = /\\)/", "NUMBER = /[0-9]+/"].join("\n"));
    // 4 levels: 5 rules, 35 frames. maxRuleDepth 6 allows 36 frames; 5
    // allows 30.
    const source = "(".repeat(4) + "1" + ")".repeat(4);
    expect(() => GrammarParser.withLexer(new GrammarLexer(source, tokens), PARENS, { maxRuleDepth: 6 }).parse())
      .not.toThrow();
    expectDepthError(
      thrown(() => GrammarParser.withLexer(new GrammarLexer(source, tokens), PARENS, { maxRuleDepth: 5 }).parse()),
      5,
    );
  });
});

// =============================================================================
// FAIL CLOSED — no alternative, optional or lookahead can step past it
// =============================================================================

describe("the refusal is fatal for the whole parse", () => {
  // `deep` recurses; every other route is a lenient catch-all that would
  // accept the same tokens flat. If the refusal were an ordinary failure,
  // the catch-all would take over and the parse would SUCCEED with a
  // different tree: input nested past the limit would steer the reading.
  const deepRule = "deep = LPAREN deep RPAREN | NUMBER ;";
  const anyRule = "flat = { LPAREN | RPAREN | NUMBER } ;";
  const lenient: Record<string, ParserGrammar> = {
    "a later alternative": parseParserGrammar(`start = deep | flat ;\n${deepRule}\n${anyRule}`),
    "an optional": parseParserGrammar(`start = [ deep ] flat ;\n${deepRule}\n${anyRule}`),
    "a negative lookahead": parseParserGrammar(`start = !deep flat ;\n${deepRule}\n${anyRule}`),
    "a repetition": parseParserGrammar(`start = { deep } flat ;\n${deepRule}\n${anyRule}`),
  };

  for (const [route, grammar] of Object.entries(lenient)) {
    it(`does not fall back to ${route}`, () => {
      // Positive control: shallow input is never a depth error. (It parses,
      // except through `!deep`, which fails ordinarily because `deep`
      // matches.)
      try {
        new GrammarParser(nestedParens(3), grammar, { maxRuleDepth: 16 }).parse();
      } catch (e) {
        expect((e as GrammarParseError).depthExceeded).toBe(false);
      }
      // Past the limit, the catch-all must not rescue it.
      const e = thrown(() => new GrammarParser(nestedParens(40), grammar, { maxRuleDepth: 16 }).parse());
      expectDepthError(e, 16);
    });
  }

  it("negative control: an ordinary failure in `deep` does fall back", () => {
    // Unbalanced input fails `deep` normally (not by depth), and the
    // catch-all accepts it. This is the behavior the refusal must NOT get.
    const tokens = nestedParens(3).filter((t, i) => i !== 4); // drop one RPAREN
    const ast = new GrammarParser(tokens, lenient["a later alternative"], { maxRuleDepth: 16 }).parse();
    expect(ast.children[0]).toHaveProperty("ruleName", "flat");
  });

  it("is sticky: parse() again throws the same error", () => {
    const parser = new GrammarParser(nestedParens(40), PARENS, { maxRuleDepth: 16 });
    const first = thrown(() => parser.parse());
    expectDepthError(first, 16);
    expect(thrown(() => parser.parse())).toBe(first);
  });
});

// =============================================================================
// PACKRAT MEMO AND F12 RE-READING
// =============================================================================

describe("interaction with the packrat memo", () => {
  it("a memo hit at the limit costs no depth and replays the result", () => {
    // start(1) -> probe(2) fails on W, and the failure is memoized. The
    // second choice middle(2) asks for probe at the same position: a memo
    // hit, answered without descending, so a limit of 2 is enough and
    // middle goes on to match W.
    const grammar = parseParserGrammar(
      ["start = probe X | middle ;", "middle = probe Z | W ;", "probe = A ;"].join("\n"),
    );
    // (The frame limit is lifted: this is about the rule count. A memo hit
    // still counts the two frames the rule reference itself costs, because
    // those frames are really on the stack.)
    const tokens = [tok("W", "w", 1), tok("EOF", "", 2)];
    const ast = withoutFrameLimit(new GrammarParser(tokens, grammar, { maxRuleDepth: 2 })).parse();
    expect(collectTokens(ast).map((t) => t.type)).toEqual(["W"]);
    // Control: the same probe as a fresh descent at depth 3 is refused.
    const deeper = parseParserGrammar(["start = middle ;", "middle = probe Z | W ;", "probe = A ;"].join("\n"));
    expectDepthError(
      thrown(() => withoutFrameLimit(new GrammarParser(tokens, deeper, { maxRuleDepth: 2 })).parse()),
      2,
    );
  });
});

describe("left recursion and tree height", () => {
  // expr = expr PLUS NUMBER | NUMBER, on 1 + 1 + ... + 1. Growing the
  // left-recursive match is a loop with one rule open, but each turn wraps
  // the tree in one more node: m additions make a tree m + 1 nodes tall.
  // The height is held to the same limit, so every recursive walk of the
  // tree afterwards is bounded too.
  const grammar = parseParserGrammar("expr = expr PLUS NUMBER | NUMBER ;");
  const chain = (m: number): Token[] => {
    const tokens: Token[] = [tok("NUMBER", "1", 1)];
    for (let i = 0; i < m; i++) tokens.push(tok("PLUS", "+", 2 * i + 2), tok("NUMBER", "1", 2 * i + 3));
    tokens.push(tok("EOF", "", 2 * m + 2));
    return tokens;
  };

  it("positive control: a short chain parses", () => {
    expect(exprDepth(new GrammarParser(chain(10), grammar).parse())).toBe(11);
  });

  it("a chain exactly as tall as the limit parses", () => {
    const ast = new GrammarParser(chain(DEFAULT_MAX_RULE_DEPTH - 1), grammar).parse();
    expect(exprDepth(ast)).toBe(DEFAULT_MAX_RULE_DEPTH);
  });

  it("one more term is the depth error", () => {
    expectDepthError(
      thrown(() => new GrammarParser(chain(DEFAULT_MAX_RULE_DEPTH), grammar).parse()),
      DEFAULT_MAX_RULE_DEPTH,
    );
  });

  it("20,000 terms is the same error, quickly", () => {
    expectDepthError(thrown(() => new GrammarParser(chain(20_000), grammar).parse()), DEFAULT_MAX_RULE_DEPTH);
  });

  it("negative control: without the limit, 20,000 terms overflow the stack", () => {
    // The parse itself overflows: finding the first token of each new node
    // walks down the whole left spine.
    const parser = withoutLimit(new GrammarParser(chain(20_000), grammar));
    expect(thrown(() => parser.parse())).toBeInstanceOf(RangeError);
  });
});

describe("interaction with F12 re-reading", () => {
  // The toy language from relex.test.ts: `/` is first guessed as the start
  // of a regular expression and re-read as division where the grammar
  // needs SLASH. `a / (((b))) / c;` re-reads the first `/`, then nests.
  const TOKENS = parseTokenGrammar([
    "NAME = /[a-z]+/",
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
  const GRAMMAR = parseParserGrammar([
    "relex:",
    "  SLASH from REGEX in mode div",
    "program = { stmt } ;",
    "stmt = expr SEMI ;",
    "expr = term { SLASH term } ;",
    "term = NAME | REGEX | LPAREN expr RPAREN ;",
  ].join("\n"));
  const source = (d: number) => `a / ${"(".repeat(d)}b${")".repeat(d)} / c;`;

  it("positive control: a re-read followed by shallow nesting parses", () => {
    const parser = GrammarParser.withLexer(new GrammarLexer(source(5), TOKENS), GRAMMAR);
    const ast = parser.parse();
    expect(collectTokens(ast).filter((t) => t.type === "SLASH")).toHaveLength(2);
    expect(parser.relexStats().attempts).toBeGreaterThan(0);
  });

  it("nesting past the limit after a re-read is the depth error", () => {
    // Each parenthesis opens two rules (term, expr).
    const parser = GrammarParser.withLexer(new GrammarLexer(source(100_000), TOKENS), GRAMMAR);
    expectDepthError(thrown(() => parser.parse()), DEFAULT_MAX_RULE_DEPTH);
    expect(parser.relexStats().attempts).toBeGreaterThan(0);
  });

  it("negative control: without the limit the same input overflows the stack", () => {
    const parser = withoutLimit(GrammarParser.withLexer(new GrammarLexer(source(100_000), TOKENS), GRAMMAR));
    expect(thrown(() => parser.parse())).toBeInstanceOf(RangeError);
  });
});

// =============================================================================
// THE SPLIT ELEMENT MATCHERS
// =============================================================================
//
// Making room under the stack meant splitting the one big element `switch`
// into a small method per element kind. These pin the two kinds the other
// suites do not reach, with their failure paths.

describe("one-or-more and separated repetition", () => {
  const items = (...types: string[]) => [...types.map((t, i) => tok(t, t.toLowerCase(), i + 1)), tok("EOF", "", 99)];

  it("{ A }+ needs one match and takes as many as follow", () => {
    const grammar = parseParserGrammar("list = { A }+ ;");
    expect(collectTokens(new GrammarParser(items("A", "A", "A"), grammar).parse())).toHaveLength(3);
    expect(() => new GrammarParser(items("B"), grammar).parse()).toThrow(GrammarParseError);
  });

  // The grammar-text reader does not accept `{ A // COMMA }` yet, so these
  // build the compiled form directly, as a `_grammar.ts` module would.
  const separated = (atLeastOne: boolean, after: string[]): ParserGrammar => ({
    version: 1,
    rules: [{
      name: "list",
      lineNumber: 1,
      body: {
        type: "sequence",
        elements: [
          {
            type: "separated_repetition",
            element: { type: "token_reference", name: "A" },
            separator: { type: "token_reference", name: "COMMA" },
            atLeastOne,
          },
          ...after.map((name) => ({ type: "token_reference" as const, name })),
        ],
      },
    }],
  });

  it("{ A // COMMA } takes separated items, and zero of them", () => {
    const grammar = separated(false, ["B"]);
    const ast = new GrammarParser(items("A", "COMMA", "A", "COMMA", "A", "B"), grammar).parse();
    expect(collectTokens(ast).map((t) => t.type)).toEqual(["A", "COMMA", "A", "COMMA", "A", "B"]);
    expect(collectTokens(new GrammarParser(items("B"), grammar).parse())).toHaveLength(1);
  });

  it("{ A // COMMA } gives back a trailing separator", () => {
    // A COMMA with no A after it is not part of the list; the element
    // after the list then sees it.
    const grammar = separated(false, ["COMMA", "B"]);
    const ast = new GrammarParser(items("A", "COMMA", "A", "COMMA", "B"), grammar).parse();
    expect(collectTokens(ast)).toHaveLength(5);
  });

  it("{ A // COMMA }+ needs at least one item", () => {
    const grammar = separated(true, ["B"]);
    expect(collectTokens(new GrammarParser(items("A", "B"), grammar).parse())).toHaveLength(2);
    expect(() => new GrammarParser(items("B"), grammar).parse()).toThrow(GrammarParseError);
  });
});
