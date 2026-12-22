/**
 * ts5.8 grammar gaps (#21879).
 *
 * The grammar parser is an ordered-choice packrat PEG: an alternation
 * commits to the FIRST alternative that matches and never comes back when a
 * later token fails. Contextual words such as `keyof`, `readonly`, `infer`,
 * `type` and `as` lex as NAME, so a rule that accepts a bare NAME matches a
 * prefix of the form that starts with the word. ts5.8.grammar had six gaps
 * of that kind or of plain omission; the compiled `_grammar_ts5_8.ts` is
 * regenerated from the fixed grammar:
 *
 *     rule                  source that did not parse
 *     --------------------  ------------------------------------
 *     primary_type          keyof T, readonly T[], infer U
 *     conditional_type      T extends U ? X : Y
 *     import/export spec.   { type X }, { type X as Y }
 *     typed_parameter_list  f(a, b,)
 *     call_expression       super(1)
 *     ts_as_expression      x as const, x as unknown as T
 *
 * The second group checks the forms the new ordering must keep: `{ type }`
 * and `{ type as t }` still import a binding NAMED `type`, a rest parameter
 * still follows a comma, and generic array types and unions still parse.
 *
 * Like `assignment-order.test.ts`, these tests drive the compiled ts5.8
 * PARSER_GRAMMAR directly with the ts5.8 token stream, so they do not
 * depend on how `parseTypescript` selects a grammar (#22215).
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { GrammarParser, isASTNode } from "@coding-adventures/parser";
import { tokenizeTypescript } from "@coding-adventures/typescript-lexer";
import type { ASTNode } from "@coding-adventures/parser";
import { PARSER_GRAMMAR as TS5_8 } from "../src/_grammar_ts5_8.js";
import { parseTypescript } from "../src/index.js";

function parse(source: string): ASTNode {
  return new GrammarParser(tokenizeTypescript(source, "ts5.8"), TS5_8).parse();
}

/** Every node whose rule is `ruleName`, depth first. */
function findNodes(node: ASTNode, ruleName: string): ASTNode[] {
  const results: ASTNode[] = [];
  if (node.ruleName === ruleName) results.push(node);
  for (const child of node.children) {
    if (isASTNode(child)) results.push(...findNodes(child, ruleName));
  }
  return results;
}

/** The values of `node`'s direct token children, joined by spaces. */
function tokensOf(node: ASTNode): string {
  return node.children
    .filter((child) => !isASTNode(child))
    .map((child) => (child as { value: string }).value)
    .join(" ");
}

/** `tokensOf` for every `ruleName` node in `ast`. */
function allTokens(ast: ASTNode, ruleName: string): string[] {
  return findNodes(ast, ruleName).map(tokensOf);
}

/** True if some `ruleName` node's first child is the token `first`. */
function someStartsWith(ast: ASTNode, ruleName: string, first: string): boolean {
  return findNodes(ast, ruleName).some((node) => {
    const child = node.children[0];
    return !isASTNode(child) && (child as { value: string }).value === first;
  });
}

describe("ts5.8 grammar gaps (#21879): new forms", () => {
  it("parses the keyof type operator", () => {
    expect(someStartsWith(parse("let k: keyof T;"), "primary_type", "keyof")).toBe(true);
  });

  it("parses readonly array types", () => {
    expect(someStartsWith(parse("let m: readonly number[];"), "primary_type", "readonly")).toBe(true);
  });

  it("builds the extends form of conditional_type, with infer", () => {
    const ast = parse("type A<T> = T extends Array<infer U> ? U : never;");
    expect(allTokens(ast, "conditional_type")).toContain("extends ? :");
    expect(allTokens(ast, "primary_type")).toContain("infer U");
  });

  it("parses type-only import specifiers", () => {
    expect(allTokens(parse('import { type X, y } from "z";'), "import_specifier")).toEqual([
      "type X",
      "y",
    ]);
    expect(allTokens(parse('import { type X as Y } from "z";'), "import_specifier")).toEqual([
      "type X as Y",
    ]);
  });

  it("parses type-only export specifiers", () => {
    expect(allTokens(parse("export { type X, y };"), "export_specifier")).toEqual(["type X", "y"]);
  });

  it("accepts a trailing comma after the last typed parameter", () => {
    const lists = findNodes(parse("function f(a: number, b: string,) {}"), "typed_parameter_list");
    expect(lists).toHaveLength(1);
    expect(findNodes(lists[0], "typed_parameter")).toHaveLength(2);
    const last = lists[0].children[lists[0].children.length - 1];
    expect((last as { value: string }).value).toBe(",");
  });

  it("parses super(...) as a call_expression", () => {
    const ast = parse("class A extends B { constructor() { super(1); } }");
    expect(someStartsWith(ast, "call_expression", "super")).toBe(true);
  });

  it("parses as const", () => {
    expect(allTokens(parse("const a = [1, 2] as const;"), "ts_as_expression")).toEqual([
      "as const",
    ]);
  });

  it("parses an as chain", () => {
    const nodes = findNodes(parse("const a = b as unknown as C;"), "ts_as_expression");
    expect(nodes).toHaveLength(1);
    expect(tokensOf(nodes[0])).toBe("as as");
    const types = nodes[0].children.filter(
      (child) => isASTNode(child) && child.ruleName === "type_expression",
    );
    expect(types).toHaveLength(2);
  });
});

describe("ts5.8 grammar gaps (#21879): kept forms", () => {
  it("still imports a binding named type", () => {
    expect(allTokens(parse('import { type } from "z";'), "import_specifier")).toEqual(["type"]);
  });

  it("still imports a binding named type with an alias", () => {
    expect(allTokens(parse('import { type as t } from "z";'), "import_specifier")).toEqual([
      "type as t",
    ]);
  });

  it("still parses a rest parameter after a comma", () => {
    expect(findNodes(parse("function f(a, ...r) {}"), "rest_typed_parameter")).toHaveLength(1);
  });

  it("still parses generic array types", () => {
    const ast = parse("let z: Foo<Bar>[];");
    const names = findNodes(ast, "type_reference").map(
      (ref) => (ref.children[0] as { value: string }).value,
    );
    expect(names).toEqual(["Foo", "Bar"]);
    expect(findNodes(ast, "type_arguments")).toHaveLength(1);
  });

  it("still parses union types", () => {
    expect(allTokens(parse("let u: A | B | C;"), "union_type")).toContain("| |");
  });
});

/*
 * End to end through the public entry point. Since #22215,
 * `parseTypescript(source, "ts5.8")` selects the compiled ts5.8 grammar, so
 * every form above must also parse there. If the selection ever falls back
 * to the generic grammar again, these fail even though the direct tests
 * above still pass.
 */
describe("parseTypescript(source, 'ts5.8') uses the fixed grammar", () => {
  const forms = [
    "type A = keyof T;",
    "let r: readonly T[];",
    "type C<T> = T extends string ? 1 : 2;",
    "import { type X as Y } from 'm';",
    "export { type X };",
    "function f(a: number, b: string,) {}",
    "class B extends A { constructor() { super(1); } }",
    "let x = y as const;",
    "let z = w as unknown as T;",
  ];
  for (const source of forms) {
    it(`parses ${source}`, () => {
      expect(parseTypescript(source, "ts5.8").ruleName).toBe("program");
    });
  }
});
