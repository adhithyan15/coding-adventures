import { describe, expect, it } from "@coding-adventures/test-bootstrap";

import {
  parseParserGrammar,
  parseTokenGrammar,
  validateParserGrammar,
  validateTokenGrammar,
} from "../src/index.js";

describe("grammar declaration validation", () => {
  it("retains layout, context and soft keywords alongside an explicit case setting", () => {
    const grammar = parseTokenGrammar([
      "mode: layout",
      "case_sensitive: false",
      "escapes: none",
      "layout_keywords:",
      "  do",
      "context_keywords:",
      "  as",
      "soft_keywords:",
      "  case",
      "errors:",
      '  UNKNOWN = "?"',
      'NAME = /[a-z]+/',
    ].join("\n"));
    expect(grammar.layoutKeywords).toEqual(["do"]);
    expect(grammar.contextKeywords).toEqual(["as"]);
    expect(grammar.softKeywords).toEqual(["case"]);
    expect(grammar.caseSensitive).toBe(false);
    expect(grammar.escapeMode).toBe("none");
    expect(grammar.definitions.map(({ name }) => name)).toEqual(["NAME"]);
    expect(validateTokenGrammar(grammar)).toEqual([]);
  });

  it("ignores a comment with an empty annotation key", () => {
    const grammar = parseTokenGrammar('# @!\nNAME = "name"\n');
    expect(grammar.definitions[0].name).toBe("NAME");
    expect(grammar.version).toBe(0);
  });

  for (const [source, message] of [
    ["case_sensitive:\n", "Missing value after 'case_sensitive:'"],
    [' = "name"\n', "Missing token name before '='"],
    ['token-name = "name"\n', "Invalid token name: 'token-name'"],
    ["transitions:\n  on NAME ->\n", "has no actions"],
    ["transitions:\n  on ( | ) -> pop\n", "has no trigger tokens"],
    ["transitions:\n  on NAME -> , ,\n", "has no valid actions"],
  ] as const) {
    it(`refuses ${message}`, () => {
      expect(() => parseTokenGrammar(source)).toThrow(message);
    });
  }

  it("diagnoses invalid mode, escape mode and pattern together", () => {
    const grammar = parseTokenGrammar('mode: unsupported\nescapes: unsupported\nEMPTY = "data"\n');
    const definitions = grammar.definitions.map((definition) => ({ ...definition, pattern: "" }));
    expect(validateTokenGrammar({ ...grammar, definitions })).toEqual([
      "Line 3: Empty pattern for token 'EMPTY'",
      "Unknown mode: 'unsupported'",
      "Unknown escapes mode: 'unsupported'",
    ]);
  });

  it("requires declared layout keywords on parsed and assembled grammars", () => {
    const grammar = parseTokenGrammar('mode: layout\nNAME = "name"\n');
    const expected = ["Layout mode requires a non-empty layoutKeywords list"];
    expect(validateTokenGrammar(grammar)).toEqual(expected);
    expect(validateTokenGrammar({ ...grammar, layoutKeywords: [] })).toEqual(expected);
  });

  it("reschedules earlier parser references when a nullable predicate is discovered", () => {
    const grammar = parseParserGrammar([
      "program = { pending } ;",
      "next = @no_space_before ;",
      "pending = next ;",
    ].join("\n"));
    expect(validateParserGrammar(grammar)).toEqual([
      "Line 1: Rule 'program' has a nullable repetition containing a token-adjacency predicate",
    ]);
  });
});
