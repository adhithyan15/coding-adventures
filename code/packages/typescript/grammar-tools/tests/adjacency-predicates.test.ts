import { describe, expect, it } from "@coding-adventures/test-bootstrap";

import {
  compileParserGrammar,
  grammarRuleReferences,
  grammarTokenReferences,
  parseParserGrammar,
  validateParserGrammar,
} from "../src/index.js";

describe("F11 token-adjacency grammar", () => {
  it("reads and emits each closed predicate as one zero-width element", () => {
    const predicates = [
      "space_before", "no_space_before", "newline_before", "no_newline_before",
      "space_after_next", "no_space_after_next",
    ];
    for (const predicate of predicates) {
      const grammar = parseParserGrammar("program = @" + predicate + " ;");
      expect(grammar.rules[0].body).toEqual({ type: "adjacency_predicate", predicate });
      expect([...grammarTokenReferences(grammar)]).toEqual([]);
      expect([...grammarRuleReferences(grammar)]).toEqual([]);
      expect(compileParserGrammar(grammar)).toContain(JSON.stringify(predicate));
    }
  });

  it("binds lookahead to the predicate and keeps consuming repetitions valid", () => {
    const grammar = parseParserGrammar(
      "program = NAME { !@space_after_next MINUS [ &@no_space_before ] NAME } ;",
    );
    expect(validateParserGrammar(grammar)).toEqual([]);
    expect(compileParserGrammar(grammar)).toContain(
      '{ type: "negative_lookahead", element: { type: "adjacency_predicate", predicate: "space_after_next" } }',
    );
  });

  it("refuses unknown, bare, split, and automatic-insertion annotations", () => {
    for (const element of ["@ ", "@Space_before", "@asi(SEMICOLON)", "@ space_before", "@adjacent"]) {
      expect(() => parseParserGrammar("\nprogram = " + element + " ;")).toThrow("Line 2");
    }
  });

  it("detects nullable predicate repetitions through alternatives, separators and rule references", () => {
    for (const source of [
      "program = { @space_before | NAME } ;",
      "program = { @space_before [ NAME ] }+ ;",
      "program = { [ NAME ] // @space_after_next } ;",
      "program = { pending } ;\npending = next ;\nnext = @no_space_before ;",
    ]) {
      expect(validateParserGrammar(parseParserGrammar(source)).some(
        (issue) => issue.includes("nullable") && issue.includes("adjacency"),
      )).toBe(true);
    }
    expect(validateParserGrammar(parseParserGrammar("program = { [ NAME ] } ;"))).toEqual([]);
  });
});
