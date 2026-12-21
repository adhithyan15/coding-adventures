/**
 * Tests for the TypeScript Parser (TypeScript).
 *
 * These tests verify that the grammar-driven parser correctly parses TypeScript
 * source code when loaded with the `typescript.grammar` file.
 *
 * TypeScript grammar features:
 * - `var_declaration` rule: `let x = 1 + 2;`
 * - Semicolons terminate statements
 * - The `factor` rule includes KEYWORD (for `true`, `false`, `null`, `undefined`)
 * - TypeScript-specific keywords like `interface`, `type`, `number` are recognized
 *
 * Version-aware API (added in v0.2.0)
 * ------------------------------------
 *
 * `parseTypescript(source, version?)` accepts an optional TypeScript version
 * string (`"ts1.0"` … `"ts5.8"`). The version selects both the lexer's token
 * grammar and the parser grammar for that release (#21928); omitting it uses
 * the generic grammars (backwards-compatible with v0.1.x).
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { parseTypescript } from "../src/parser.js";
import {
  DEFAULT_MAX_RULE_DEPTH,
  GrammarParseError,
  GrammarParser,
  isASTNode,
} from "@coding-adventures/parser";
import { tokenizeTypescript } from "@coding-adventures/typescript-lexer";
import { PARSER_GRAMMAR as GENERIC_PARSER_GRAMMAR } from "../src/_grammar.js";
import type { ASTNode } from "@coding-adventures/parser";
import type { Token } from "@coding-adventures/lexer";

function findNodes(node: ASTNode, ruleName: string): ASTNode[] {
  const results: ASTNode[] = [];
  if (node.ruleName === ruleName) results.push(node);
  for (const child of node.children) {
    if (isASTNode(child)) results.push(...findNodes(child, ruleName));
  }
  return results;
}

function findTokens(node: ASTNode): Token[] {
  const tokens: Token[] = [];
  for (const child of node.children) {
    if (isASTNode(child)) {
      tokens.push(...findTokens(child));
    } else {
      tokens.push(child as Token);
    }
  }
  return tokens;
}

describe("variable declarations", () => {
  it("parses let x = 1 + 2;", () => {
    const ast = parseTypescript("let x = 1 + 2;");
    expect(ast.ruleName).toBe("program");

    const varDecls = findNodes(ast, "var_declaration");
    expect(varDecls).toHaveLength(1);

    const tokens = findTokens(varDecls[0]);
    const keywords = tokens.filter((t) => t.type === "KEYWORD");
    expect(keywords[0].value).toBe("let");

    const names = tokens.filter((t) => t.type === "NAME");
    expect(names[0].value).toBe("x");
  });

  it("parses const y = 42;", () => {
    const ast = parseTypescript("const y = 42;");

    const varDecls = findNodes(ast, "var_declaration");
    expect(varDecls).toHaveLength(1);

    const tokens = findTokens(varDecls[0]);
    const keywords = tokens.filter((t) => t.type === "KEYWORD");
    expect(keywords[0].value).toBe("const");
  });
});

describe("expression statements", () => {
  it("parses 1 + 2;", () => {
    const ast = parseTypescript("1 + 2;");
    expect(ast.ruleName).toBe("program");

    const exprStmts = findNodes(ast, "expression_stmt");
    expect(exprStmts).toHaveLength(1);
  });
});

describe("operator precedence", () => {
  it("parses 1 + 2 * 3; — multiplication before addition", () => {
    const ast = parseTypescript("1 + 2 * 3;");

    const expressions = findNodes(ast, "expression");
    expect(expressions.length).toBeGreaterThanOrEqual(1);

    // STAR should be inside a term, not at expression level
    const terms = findNodes(ast, "term");
    const starTerms = terms.filter((t) =>
      t.children.some((c) => !isASTNode(c) && (c as Token).value === "*")
    );
    expect(starTerms).toHaveLength(1);
  });
});

describe("multiple statements", () => {
  it("parses two variable declarations", () => {
    const ast = parseTypescript("let x = 1;let y = 2;");

    const varDecls = findNodes(ast, "var_declaration");
    expect(varDecls).toHaveLength(2);
  });
});

describe("assignments", () => {
  it("parses x = 5;", () => {
    const ast = parseTypescript("x = 5;");

    const assignments = findNodes(ast, "assignment");
    expect(assignments).toHaveLength(1);
  });
});

// ---------------------------------------------------------------------------
// Version-aware API tests
// ---------------------------------------------------------------------------
//
// The version picks the lexer's token grammar AND the parser grammar
// (#21928). The versioned grammars use the ECMAScript specification's rule
// names (`lexical_declaration` for let/const, `variable_statement` for var),
// where the generic teaching grammar has one `var_declaration`.

/** Every rule name that appears in the tree. */
function ruleNames(node: ASTNode): Set<string> {
  const names = new Set<string>([node.ruleName]);
  for (const child of node.children) {
    if (isASTNode(child)) for (const name of ruleNames(child)) names.add(name);
  }
  return names;
}

// A program each version should parse, and rules its tree must contain.
// TypeScript 1.0 predates `let`/`const` (1.4), so its program uses `var`.
const COMMON = [
  "var a: number = 1;",
  "function f(b: number): number { if (b) { return b + 1; } return 0; }",
  "interface P { x: number; y: string; }",
  "class C { m(): void {} }",
  "type T = string;",
  "f(a) * 2;",
].join("\n");
const COMMON_RULES = [
  "variable_statement",
  "function_declaration",
  "if_statement",
  "return_statement",
  "interface_declaration",
  "ts_class_declaration",
  "type_alias_declaration",
  "expression_statement",
];
const LEXICAL = "let c = 2;\nconst d = 3;";
const REPRESENTATIVE: ReadonlyArray<{ version: string; source: string; rules: string[] }> = [
  { version: "ts1.0", source: COMMON, rules: COMMON_RULES },
  { version: "ts2.0", source: `${COMMON}\n${LEXICAL}`, rules: [...COMMON_RULES, "lexical_declaration"] },
  { version: "ts3.0", source: `${COMMON}\n${LEXICAL}`, rules: [...COMMON_RULES, "lexical_declaration"] },
  { version: "ts4.0", source: `${COMMON}\n${LEXICAL}`, rules: [...COMMON_RULES, "lexical_declaration"] },
  { version: "ts5.0", source: `${COMMON}\n${LEXICAL}`, rules: [...COMMON_RULES, "lexical_declaration"] },
  {
    version: "ts5.8",
    source: `${COMMON}\n${LEXICAL}\nlet s = \`a\${c}b\${d}e\`;`,
    rules: [...COMMON_RULES, "lexical_declaration", "template_literal"],
  },
];

describe("version-aware parsing", () => {
  it("parses with no version (generic grammar — backwards compatible)", () => {
    const ast = parseTypescript("let x = 1;");
    expect(ast.ruleName).toBe("program");
    const varDecls = findNodes(ast, "var_declaration");
    expect(varDecls).toHaveLength(1);
  });

  it("parses with empty string version (same as no version)", () => {
    const ast = parseTypescript("let x = 1;", "");
    expect(ast.ruleName).toBe("program");
    expect(findNodes(ast, "var_declaration")).toHaveLength(1);
  });

  for (const { version, source, rules } of REPRESENTATIVE) {
    it(`parses a representative ${version} program with the ${version} grammar`, () => {
      const ast = parseTypescript(source, version);
      expect(ast.ruleName).toBe("program");
      const names = ruleNames(ast);
      for (const rule of rules) expect(names.has(rule)).toBe(true);
      // Never the generic grammar's rules.
      expect(names.has("var_declaration")).toBe(false);
    });
  }

  it("the version selects the parser grammar, not only the lexer", () => {
    // Same source, two grammars, two tree shapes.
    expect(findNodes(parseTypescript("let x = 1;"), "var_declaration")).toHaveLength(1);
    const versioned = parseTypescript("let x = 1;", "ts5.8");
    expect(findNodes(versioned, "var_declaration")).toHaveLength(0);
    expect(findNodes(versioned, "lexical_declaration")).toHaveLength(1);
  });

  it("each version's grammar knows only its release: ts1.0 has no let", () => {
    // `let` arrived in TypeScript 1.4. The generic grammar takes it; the
    // ts1.0 grammar reads `let` as a name and fails at `x`.
    expect(() => parseTypescript("let x = 1;", "ts1.0")).toThrow(GrammarParseError);
    expect(parseTypescript("let x = 1;", "ts2.0").ruleName).toBe("program");
  });

  it("throws for unknown TypeScript version", () => {
    expect(() => parseTypescript("let x = 1;", "ts99.0")).toThrow(
      /Unknown TypeScript version "ts99.0". Valid values: ts1.0, ts2.0, ts3.0, ts4.0, ts5.0, ts5.8/
    );
  });

  it("refuses names inherited from Object.prototype", () => {
    // A plain-object table would find these on the prototype.
    for (const version of ["constructor", "__proto__", "toString", "hasOwnProperty"]) {
      expect(() => parseTypescript("let x = 1;", version)).toThrow(
        new RegExp(`Unknown TypeScript version "${version}"`)
      );
    }
  });
});

// ---------------------------------------------------------------------------
// ts5.8 template literals, through the public API
// ---------------------------------------------------------------------------
//
// The ts5.8 lexer uses lexer modes to split a template literal at each
// `${ ... }` substitution:
//
//   source           tokens
//   ---------------  -----------------------------------------------------
//   `plain`          TEMPLATE_NO_SUB
//   `a${b}c`         TEMPLATE_HEAD  b  TEMPLATE_TAIL
//   `a${b}c${d}e`    TEMPLATE_HEAD  b  TEMPLATE_MIDDLE  d  TEMPLATE_TAIL
//   `${a}${b}`       TEMPLATE_HEAD  a  TEMPLATE_MIDDLE  b  TEMPLATE_TAIL
//
// Every substitution is followed by MIDDLE or TAIL, so the grammar rule has
// to read one more expression before the closing TEMPLATE_TAIL:
//
//   template_literal = TEMPLATE_NO_SUB
//                    | TEMPLATE_HEAD { expression TEMPLATE_MIDDLE }
//                      expression TEMPLATE_TAIL ;
//
// The old rule (`TEMPLATE_HEAD { template_span } TEMPLATE_TAIL`, with
// `template_span = expression TEMPLATE_MIDDLE`) dropped that last
// expression, so any template with a substitution failed to parse (#21919).
//
// These tests used to drive the compiled ts5.8 grammar by hand, because
// `parseTypescript` parsed every version with the generic grammar. Since
// #21928 they go through the public API.

function parseTs58(source: string): ASTNode {
  return parseTypescript(source, "ts5.8");
}

describe("ts5.8 template literals", () => {
  it("parseTypescript(\"let x = `a${b}c`;\", \"ts5.8\") parses", () => {
    const ast = parseTypescript("let x = `a${b}c`;", "ts5.8");
    expect(ast.ruleName).toBe("program");
    expect(findNodes(ast, "template_literal")).toHaveLength(1);
  });

  it("negative control: the generic grammar cannot read the ts5.8 tokens", () => {
    // What parseTypescript did before #21928: ts5.8 tokens, generic rules.
    const tokens = tokenizeTypescript("let x = `a${b}c`;", "ts5.8");
    expect(() => new GrammarParser(tokens, GENERIC_PARSER_GRAMMAR).parse()).toThrow(
      /Expected NUMBER or STRING/
    );
  });

  it("parses a template with one substitution", () => {
    const ast = parseTs58("let x = `a${b}c`;");
    expect(ast.ruleName).toBe("program");
    const templates = findNodes(ast, "template_literal");
    expect(templates).toHaveLength(1);
    const types = findTokens(templates[0]).map((t) => t.type);
    expect(types).toEqual(["TEMPLATE_HEAD", "NAME", "TEMPLATE_TAIL"]);
  });

  it("parses a template with two substitutions", () => {
    const ast = parseTs58("let y = `a${b}c${d}e`;");
    const templates = findNodes(ast, "template_literal");
    expect(templates).toHaveLength(1);
    const types = findTokens(templates[0]).map((t) => t.type);
    expect(types).toEqual([
      "TEMPLATE_HEAD",
      "NAME",
      "TEMPLATE_MIDDLE",
      "NAME",
      "TEMPLATE_TAIL",
    ]);
  });

  it("parses a template with no substitution", () => {
    const ast = parseTs58("let z = `plain`;");
    const templates = findNodes(ast, "template_literal");
    expect(templates).toHaveLength(1);
    const types = findTokens(templates[0]).map((t) => t.type);
    expect(types).toEqual(["TEMPLATE_NO_SUB"]);
  });

  it("parses a template made only of substitutions", () => {
    const ast = parseTs58("let w = `${a}${b}`;");
    const templates = findNodes(ast, "template_literal");
    expect(templates).toHaveLength(1);
    const types = findTokens(templates[0]).map((t) => t.type);
    expect(types).toEqual([
      "TEMPLATE_HEAD",
      "NAME",
      "TEMPLATE_MIDDLE",
      "NAME",
      "TEMPLATE_TAIL",
    ]);
  });
});

// ---------------------------------------------------------------------------
// Hostile nesting
// ---------------------------------------------------------------------------
//
// The shared GrammarParser refuses input nested deeper than its depth
// limits (256 rules, 1,536 frames) with a GrammarParseError instead of
// overflowing the JavaScript stack. ts5.8 spends 21 rules per parenthesis,
// so the limit falls between 5 and 20 nested parentheses here.

describe("deeply nested input", () => {
  const nested = (d: number) => `let x = ${"(".repeat(d)}1${")".repeat(d)};`;

  for (const version of [undefined, "ts1.0", "ts5.8"]) {
    it(`positive control: 5 nested parentheses parse (${version ?? "generic"})`, () => {
      const source = version === "ts1.0" ? nested(5).replace("let", "var") : nested(5);
      expect(parseTypescript(source, version).ruleName).toBe("program");
    });

    it(`100,000 nested parentheses are a parse error, not a RangeError (${version ?? "generic"})`, () => {
      const source = version === "ts1.0" ? nested(100_000).replace("let", "var") : nested(100_000);
      let caught: unknown;
      try {
        parseTypescript(source, version);
      } catch (e) {
        caught = e;
      }
      expect(caught).toBeInstanceOf(GrammarParseError);
      expect((caught as GrammarParseError).depthExceeded).toBe(true);
      expect((caught as Error).message).toContain(`(${DEFAULT_MAX_RULE_DEPTH})`);
    });
  }
});
