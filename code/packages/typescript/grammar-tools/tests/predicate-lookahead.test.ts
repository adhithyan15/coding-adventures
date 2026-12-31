import assert from "node:assert/strict";
import { test } from "node:test";
import { parseParserGrammar, validateParserGrammar } from "../src/parser-grammar.js";

function validate(source: string, maxPredicateLookahead: number): string[] {
  return validateParserGrammar(parseParserGrammar(source), undefined, { maxPredicateLookahead });
}

const error = (maximum: number) => [
  `Line 1: Rule 'start' has a predicate exceeding ${maximum} tokens of lookahead`,
];

test("uses the longest alternative and charges nested lookahead from its starting offset", () => {
  const source = [
    'start = &( NAME !pair [ "suffix" ] ) NAME ;',
    'pair = COMMA | DOT NAME ;',
  ].join("\n");
  assert.deepEqual(validate(source, 3), []);
  assert.deepEqual(validate(source, 2), error(2));
  assert.deepEqual(validateParserGrammar(parseParserGrammar(source)), []);
  assert.deepEqual(validate('start = &(!NAME COMMA) COMMA ;', 1), []);
});

test("counts indexed adjacency without consuming a token", () => {
  assert.deepEqual(validate('start = @space_before NAME ;', 1), []);
  assert.deepEqual(validate('start = @space_after_next NAME ;', 1), error(1));
  assert.deepEqual(validate('start = &(@no_space_after_next NAME) NAME ;', 2), []);
});

test("refuses variable-length and recursive operands while permitting consuming recursion outside them", () => {
  for (const expression of ['{ NAME }', '{ NAME }+', '{ NAME // COMMA }', 'loop']) {
    const suffix = expression === "loop" ? " loop = NAME [ loop ] ;" : "";
    assert.deepEqual(validate(`start = !(${expression}) NAME ;${suffix}`, 8), error(8));
  }
  assert.deepEqual(validate('start = &NAME NAME [ start ] ;', 1), []);
  assert.deepEqual(validate('start = NAME ; orphan = &orphan ;', 1), []);
  assert.deepEqual(validate('start = !missing NAME ;', 1), ["Undefined rule reference: 'missing'", ...error(1)]);
});

test("handles long chains of rule references without recursive validation", () => {
  const declarations = Array.from({ length: 3_001 }, (_, index) =>
    `r${index} = ${index === 3_000 ? "NAME" : `r${index + 1}`} ;`
  );
  assert.deepEqual(validate(["start = &r0 NAME ;", ...declarations].join("\n"), 1), []);
});

test("rejects a lookahead declaration that does not name a positive number of tokens", () => {
  const invalid = [0, -1, 1.5, Number.POSITIVE_INFINITY, Number.MAX_SAFE_INTEGER + 1];
  for (const limit of invalid) {
    assert.deepEqual(validate("start = NAME ;", limit), ["Maximum predicate lookahead must be a positive safe integer"]);
  }
  assert.deepEqual(validate("", 2), []);
});
