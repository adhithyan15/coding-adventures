/**
 * assignment_expression ordering (#22207).
 *
 * The grammar parser is an ordered-choice packrat PEG: an alternation
 * commits to the FIRST alternative that matches and never revisits that
 * choice when a later token fails. ts1.0, ts2.0, ts3.0, ts5.0 and ts5.8
 * listed `conditional_expression` first, so in `x = 5;` the conditional
 * matched `x`, the alternation was done, and the statement then failed at
 * `=`. The conditional also matches a prefix of `(a) => a` and `x as T`, so
 * arrows, `as` and `satisfies` were unreachable in ts3.0-ts5.8 (ts4.0
 * included).
 *
 * The grammars now list the assignment form first and the conditional
 * last. Which versions have which form:
 *
 *     form                          versions
 *     ----------------------------  ---------------
 *     x = 5;  a.b = c;  ...         all six
 *     x ??= y;                      ts5.0, ts5.8
 *     (a) => a                      ts2.0 and later
 *     async arrow, as, satisfies    ts3.0 and later
 *
 * These tests drive each compiled `_grammar_tsX_Y.ts` grammar directly with
 * that version's token stream, as the ts5.8 template tests in
 * `parser.test.ts` do: they do not depend on how `parseTypescript` selects a
 * grammar. The negative control moves the conditional back to the front of
 * each grammar and checks that `x = 5;` fails again.
 */

import { describe, it, expect } from "@coding-adventures/test-bootstrap";
import { GrammarParser, isASTNode } from "@coding-adventures/parser";
import { tokenizeTypescript } from "@coding-adventures/typescript-lexer";
import type { ASTNode } from "@coding-adventures/parser";
import type {
  GrammarElement,
  GrammarRule,
  ParserGrammar,
} from "@coding-adventures/grammar-tools";
import { PARSER_GRAMMAR as TS1_0 } from "../src/_grammar_ts1_0.js";
import { PARSER_GRAMMAR as TS2_0 } from "../src/_grammar_ts2_0.js";
import { PARSER_GRAMMAR as TS3_0 } from "../src/_grammar_ts3_0.js";
import { PARSER_GRAMMAR as TS4_0 } from "../src/_grammar_ts4_0.js";
import { PARSER_GRAMMAR as TS5_0 } from "../src/_grammar_ts5_0.js";
import { PARSER_GRAMMAR as TS5_8 } from "../src/_grammar_ts5_8.js";

const GRAMMARS: Record<string, ParserGrammar> = {
  "ts1.0": TS1_0,
  "ts2.0": TS2_0,
  "ts3.0": TS3_0,
  "ts4.0": TS4_0,
  "ts5.0": TS5_0,
  "ts5.8": TS5_8,
};
const VERSIONS = Object.keys(GRAMMARS);
const TS2_PLUS = VERSIONS.slice(1);
const TS3_PLUS = VERSIONS.slice(2);

function parseWith(source: string, version: string, grammar = GRAMMARS[version]): ASTNode {
  return new GrammarParser(tokenizeTypescript(source, version), grammar).parse();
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

/**
 * Every `assignment_expression` built by the assignment form, i.e. whose
 * first child is the `left_hand_side_expression`.
 */
function assignmentNodes(ast: ASTNode): ASTNode[] {
  return findNodes(ast, "assignment_expression").filter((node) => {
    const first = node.children[0];
    return isASTNode(first) && first.ruleName === "left_hand_side_expression";
  });
}

/**
 * A copy of `grammar` with `conditional_expression` moved back to the front
 * of `assignment_expression`, the order ts5.8 had before #22207.
 */
function conditionalFirst(grammar: ParserGrammar): ParserGrammar {
  const isConditional = (c: GrammarElement): boolean =>
    c.type === "rule_reference" && c.name === "conditional_expression";
  const rules = grammar.rules.map((rule): GrammarRule => {
    if (rule.name !== "assignment_expression") return rule;
    if (rule.body.type !== "alternation") {
      throw new Error(`assignment_expression is a ${rule.body.type}`);
    }
    const choices = rule.body.choices;
    const conditional = choices.filter(isConditional);
    expect(conditional).toHaveLength(1);
    return {
      ...rule,
      body: {
        type: "alternation",
        choices: [...conditional, ...choices.filter((c) => !isConditional(c))],
      },
    };
  });
  return { ...grammar, rules };
}

describe("assignment_expression order (#22207)", () => {
  it("parses assignments under every version", () => {
    const cases: Array<[string, string[]]> = [
      ["x = 5;", VERSIONS],
      ["a.b = c;", VERSIONS],
      ["a[i] += 1;", VERSIONS],
      ["x = y = z;", VERSIONS],
      ["x ??= y;", ["ts5.0", "ts5.8"]],
    ];
    for (const [source, versions] of cases) {
      for (const version of versions) {
        const nodes = assignmentNodes(parseWith(source, version));
        expect(nodes.length > 0).toBe(true);
        const operator = nodes[0].children[1];
        expect(isASTNode(operator) && operator.ruleName).toBe("assignment_operator");
      }
    }
  });

  it("nests a chained assignment to the right", () => {
    for (const version of VERSIONS) {
      const nodes = assignmentNodes(parseWith("x = y = z;", version));
      expect(nodes).toHaveLength(2);
      expect(nodes[0].children[2] === nodes[1]).toBe(true);
    }
  });

  it("still parses conditionals, arrows, async arrows, yield, as and satisfies", () => {
    const cases: Array<[string, string, string[]]> = [
      ["a ? b : c;", "conditional_expression", VERSIONS],
      ["(a) => a;", "arrow_function", TS2_PLUS],
      ["a => a;", "arrow_function", TS2_PLUS],
      ["x = (a) => a;", "arrow_function", TS2_PLUS],
      ["async (a) => a;", "async_arrow_function", TS3_PLUS],
      ["function* g() { yield x; }", "yield_expression", TS3_PLUS],
      ["x as T;", "ts_as_expression", TS3_PLUS],
      ["x satisfies T;", "ts_satisfies_expression", TS3_PLUS],
      ["x = y as T;", "ts_as_expression", TS3_PLUS],
    ];
    for (const [source, rule, versions] of cases) {
      for (const version of versions) {
        const found = findNodes(parseWith(source, version), rule);
        expect(`${version} ${source} ${rule}: ${found.length > 0}`).toBe(
          `${version} ${source} ${rule}: true`,
        );
      }
    }
    // A conditional is not mistaken for an assignment.
    for (const version of VERSIONS) {
      expect(assignmentNodes(parseWith("a ? b : c;", version))).toHaveLength(0);
    }
  });

  it("negative control: the conditional-first order fails x = 5;", () => {
    for (const version of VERSIONS) {
      const legacy = conditionalFirst(GRAMMARS[version]);
      expect(() => parseWith("x = 5;", version, legacy)).toThrow();
      // The rebuilt grammar is otherwise intact.
      expect(parseWith("a ? b : c;", version, legacy).ruleName).toBe("program");
    }
  });
});
