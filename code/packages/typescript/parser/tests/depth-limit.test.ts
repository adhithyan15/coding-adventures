/**
 * Tests for the GrammarParser rule-depth limit.
 *
 * Why this file exists
 * ====================
 *
 * GrammarParser is recursive descent: every rule it enters is a JavaScript
 * call. How deep those calls go is chosen by the input, so a few kilobytes
 * of `((((((...` used to exhaust the JavaScript stack and surface as
 * `RangeError: Maximum call stack size exceeded`. The limit turns that into
 * an ordinary `GrammarParseError` (`depthExceeded: true`) long before the
 * stack runs out, and makes it fatal for the whole parse.
 *
 * The tests below use two toy grammars where each nesting level costs
 * exactly one rule, so "at the limit" and "one past it" are exact:
 *
 *     expr = LPAREN expr RPAREN | NUMBER ;           ( ( ( 1 ) ) )
 *     expr = TEMPLATE_HEAD expr TEMPLATE_TAIL | NAME ;  `${ `${ x }` }`
 *
 * With d levels of nesting, d + 1 rules are open at the innermost `expr`.
 *
 * Every property comes with its control:
 *
 *   - a positive control well under the limit;
 *   - a negative control that removes the limit and shows the same input
 *     really does overflow the stack (so the limit is what saves us);
 *   - a measurement that the default leaves at least four times headroom
 *     below the real overflow depth.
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

/**
 * Remove the limit, for the negative controls and the measurement. The
 * field is private and the constructor refuses to raise it, so only a test
 * that reaches inside can do this; production code cannot ask for it.
 */
function withoutLimit(parser: GrammarParser): GrammarParser {
  (parser as unknown as { maxRuleDepth: number }).maxRuleDepth = Infinity;
  return parser;
}

/** How many rules were open when the stack overflowed. */
function openRules(parser: GrammarParser): number {
  return (parser as unknown as { ruleDepth: number }).ruleDepth;
}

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

describe("default limit headroom", () => {
  it("leaves at least four times headroom below the real overflow (JSON arrays)", () => {
    // JSON arrays are the grammar with the most stack per rule level of
    // those measured (see DEFAULT_MAX_RULE_DEPTH). Remove the limit, nest
    // far deeper than any stack holds, and read how many rules were open
    // when V8 gave up. This runs first in the file so the parser's frames
    // are the large unoptimized ones, the worst case.
    const grammar = parseParserGrammar(readFileSync(join(GRAMMARS, "json", "json.grammar"), "utf-8"));
    const tokens = grammarTokenize(
      "[".repeat(50_000) + "1" + "]".repeat(50_000),
      parseTokenGrammar(readFileSync(join(GRAMMARS, "json", "json.tokens"), "utf-8")),
    );
    const parser = withoutLimit(new GrammarParser(tokens, grammar));
    expect(thrown(() => parser.parse())).toBeInstanceOf(RangeError);
    expect(openRules(parser)).toBeGreaterThanOrEqual(4 * DEFAULT_MAX_RULE_DEPTH);
  });
});

// =============================================================================
// NESTED PARENTHESES AND TEMPLATES
// =============================================================================

describe("nested parentheses", () => {
  it("positive control: 10 levels, far under the limit, parse", () => {
    const ast = new GrammarParser(nestedParens(10), PARENS).parse();
    expect(exprDepth(ast)).toBe(11);
  });

  it("parse at the limit: DEFAULT_MAX_RULE_DEPTH rules open", () => {
    const d = DEFAULT_MAX_RULE_DEPTH - 1;
    const ast = new GrammarParser(nestedParens(d), PARENS).parse();
    expect(exprDepth(ast)).toBe(DEFAULT_MAX_RULE_DEPTH);
    expect(collectTokens(ast)).toHaveLength(2 * d + 1);
  });

  it("one level past the limit is a parse error, not a RangeError", () => {
    const tokens = nestedParens(DEFAULT_MAX_RULE_DEPTH);
    expectDepthError(thrown(() => new GrammarParser(tokens, PARENS).parse()), DEFAULT_MAX_RULE_DEPTH);
  });

  it("the refusal names the token where the next rule would have opened", () => {
    // Rules 1..256 are open at tokens 0..255; the 257th would start at
    // token 256, the NUMBER.
    const e = thrown(() => new GrammarParser(nestedParens(DEFAULT_MAX_RULE_DEPTH), PARENS).parse());
    expect((e as GrammarParseError).token?.type).toBe("NUMBER");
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
    const ast = new GrammarParser(nestedTemplates(DEFAULT_MAX_RULE_DEPTH - 1), TEMPLATES).parse();
    expect(exprDepth(ast)).toBe(DEFAULT_MAX_RULE_DEPTH);
  });

  it("one level past the limit is a parse error, not a RangeError", () => {
    const tokens = nestedTemplates(DEFAULT_MAX_RULE_DEPTH);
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
  it("lowers the limit", () => {
    const options = { maxRuleDepth: 8 };
    expect(exprDepth(new GrammarParser(nestedParens(7), PARENS, options).parse())).toBe(8);
    expectDepthError(thrown(() => new GrammarParser(nestedParens(8), PARENS, options).parse()), 8);
  });

  it("accepts the default itself", () => {
    const parser = new GrammarParser(nestedParens(DEFAULT_MAX_RULE_DEPTH - 1), PARENS, {
      maxRuleDepth: DEFAULT_MAX_RULE_DEPTH,
    });
    expect(exprDepth(parser.parse())).toBe(DEFAULT_MAX_RULE_DEPTH);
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
    const source = "(".repeat(5) + "1" + ")".repeat(5);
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
    const tokens = [tok("W", "w", 1), tok("EOF", "", 2)];
    const ast = new GrammarParser(tokens, grammar, { maxRuleDepth: 2 }).parse();
    expect(collectTokens(ast).map((t) => t.type)).toEqual(["W"]);
    // Control: the same probe as a fresh descent at depth 3 is refused.
    const deeper = parseParserGrammar(["start = middle ;", "middle = probe Z | W ;", "probe = A ;"].join("\n"));
    expectDepthError(thrown(() => new GrammarParser(tokens, deeper, { maxRuleDepth: 2 }).parse()), 2);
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
