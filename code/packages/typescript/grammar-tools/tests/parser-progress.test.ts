import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { parseParserGrammar, validateParserGrammar } from "../src/parser-grammar.js";
import { parseTokenGrammar, tokenNames } from "../src/token-grammar.js";

function progress(source: string): string[] {
  return validateParserGrammar(parseParserGrammar(source), undefined, { requireTokenProgress: true });
}

test("the executable generator can reject a direct or indirect same-offset call cycle", () => {
  assert.deepEqual(progress("start = start NAME | NAME ;"), [
    "Rules can recurse at the same token offset: start -> start",
  ]);
  assert.deepEqual(progress("start = NAME item ; item = [ NAME ] group ; group = & item | NAME ;"), [
    "Rules can recurse at the same token offset: item -> group -> item",
  ]);
  assert.deepEqual(progress("start = { [ NAME ] // start } NAME ;"), [
    "Rules can recurse at the same token offset: start -> start",
  ]);
});

test("lookahead and adjacency do not establish progress for the following child", () => {
  assert.deepEqual(progress('start = &"a" @space_before start | NAME ;'), [
    "Rules can recurse at the same token offset: start -> start",
  ]);
  assert.deepEqual(progress('start = !NAME start | NAME ;'), [
    "Rules can recurse at the same token offset: start -> start",
  ]);
  assert.deepEqual(progress('start = &(NAME start) NAME | INT ;'), []);
});

test("nullable rules propagate into repetition bodies and separators", () => {
  assert.deepEqual(progress("start = { section } ; section = [ name ] ; name = NAME ;"), [
    "Line 1: Rule 'start' can repeat without consuming a token",
  ]);
  assert.deepEqual(progress("start = { &NAME }+ ;"), [
    "Line 1: Rule 'start' can repeat without consuming a token",
  ]);
  assert.deepEqual(progress("start = { [ NAME ] // [ COMMA ] }+ ;"), [
    "Line 1: Rule 'start' can repeat without consuming a token",
  ]);
  assert.deepEqual(progress("start = { [ NAME ] // COMMA }+ ;"), []);
  assert.deepEqual(progress("start = { NAME // [ COMMA ] } ;"), []);
});

test("the generator starts at the first rule and preserves ordinary validation", () => {
  assert.deepEqual(progress("start = NAME ; orphan = orphan ;"), []);
  assert.deepEqual(progress("start = NAME start | NAME ;"), []);
  assert.deepEqual(progress("start = missing ;"), ["Undefined rule reference: 'missing'"]);
  assert.deepEqual(progress(""), ["Parser progress check requires a start rule"]);

  const legacy = parseParserGrammar("start = start NAME | NAME ;");
  assert.deepEqual(validateParserGrammar(legacy), []);
});

test("the canonical Warrant token and parser catalogues satisfy the progress check", () => {
  const root = new URL("../../../../grammars/warrant/", import.meta.url);
  const catalogue = parseTokenGrammar(readFileSync(new URL("warrant.tokens", root), "utf8"));
  const grammar = parseParserGrammar(readFileSync(new URL("warrant.grammar", root), "utf8"));
  assert.deepEqual(validateParserGrammar(grammar, tokenNames(catalogue), { requireTokenProgress: true, maxPredicateLookahead: 2 }), []);
});
