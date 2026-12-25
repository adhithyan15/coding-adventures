/**
 * Error-path tests for the grammar-tools CLI commands.
 *
 * These write small, deliberately broken `.tokens` / `.grammar` files into a
 * throwaway temp directory (real files, no mocks) and check that every
 * command reports the failure through its exit code rather than throwing.
 *
 *   broken.tokens   — a line that is not `NAME = pattern`        (parse error)
 *   dup.tokens      — the same token defined twice               (validation error)
 *   broken.grammar  — a rule with no `=`                         (parse error)
 *   undef.grammar   — a rule that references an undefined rule   (validation error)
 */

import { mkdtempSync, rmSync, writeFileSync } from "fs";
import { tmpdir } from "os";
import { join } from "path";
import { afterEach, beforeEach, describe, expect, it } from "@coding-adventures/test-bootstrap";

import {
  compileGrammarCommand,
  compileTokensCommand,
  validateCommand,
  validateGrammarOnly,
  validateTokensOnly,
} from "../index.js";

let dir: string;

const GOOD_TOKENS = 'NUMBER = /[0-9]+/\nPLUS = "+"\n';
const GOOD_GRAMMAR = "expr = NUMBER { PLUS NUMBER } ;\n";
const BROKEN_TOKENS = "this line is not a token definition\n";
const DUP_TOKENS = 'NUMBER = /[0-9]+/\nNUMBER = /[0-9]+/\n';
const BROKEN_GRAMMAR = "expr NUMBER ;\n";
const UNDEF_GRAMMAR = "expr = missing_rule ;\n";

function file(name: string, body: string): string {
  const p = join(dir, name);
  writeFileSync(p, body, "utf-8");
  return p;
}

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "grammar-tools-errors-"));
});

afterEach(() => {
  rmSync(dir, { recursive: true, force: true });
});

describe("validate-tokens error paths", () => {
  it("accepts a well-formed tokens file", () => {
    expect(validateTokensOnly(file("good.tokens", GOOD_TOKENS))).toBe(0);
  });
  it("reports a parse error", () => {
    expect(validateTokensOnly(file("broken.tokens", BROKEN_TOKENS))).toBe(1);
  });
  it("reports validation errors", () => {
    expect(validateTokensOnly(file("dup.tokens", DUP_TOKENS))).toBe(1);
  });
});

describe("validate-grammar error paths", () => {
  it("accepts a well-formed grammar file", () => {
    expect(validateGrammarOnly(file("good.grammar", GOOD_GRAMMAR))).toBe(0);
  });
  it("reports a parse error", () => {
    expect(validateGrammarOnly(file("broken.grammar", BROKEN_GRAMMAR))).toBe(1);
  });
  it("reports validation errors", () => {
    expect(validateGrammarOnly(file("undef.grammar", UNDEF_GRAMMAR))).toBe(1);
  });
});

describe("validate (pair) error paths", () => {
  it("passes a consistent pair", () => {
    expect(
      validateCommand(file("good.tokens", GOOD_TOKENS), file("good.grammar", GOOD_GRAMMAR)),
    ).toBe(0);
  });
  it("fails on a broken tokens file", () => {
    expect(
      validateCommand(file("broken.tokens", BROKEN_TOKENS), file("good.grammar", GOOD_GRAMMAR)),
    ).toBe(1);
  });
  it("fails on token validation errors", () => {
    expect(
      validateCommand(file("dup.tokens", DUP_TOKENS), file("good.grammar", GOOD_GRAMMAR)),
    ).toBe(1);
  });
  it("fails on a broken grammar file", () => {
    expect(
      validateCommand(file("good.tokens", GOOD_TOKENS), file("broken.grammar", BROKEN_GRAMMAR)),
    ).toBe(1);
  });
  it("fails on grammar validation errors", () => {
    expect(
      validateCommand(file("good.tokens", GOOD_TOKENS), file("undef.grammar", UNDEF_GRAMMAR)),
    ).toBe(1);
  });
  it("fails cross-validation when the grammar uses an unknown token", () => {
    expect(
      validateCommand(
        file("good.tokens", GOOD_TOKENS),
        file("cross.grammar", "expr = UNKNOWN_TOKEN ;\n"),
      ),
    ).toBe(1);
  });
  it("prints cross-validation warnings but still passes", () => {
    // MINUS is defined but never used by the grammar: a warning, not an error.
    expect(
      validateCommand(
        file("warn.tokens", GOOD_TOKENS + 'MINUS = "-"\n'),
        file("good.grammar", GOOD_GRAMMAR),
      ),
    ).toBe(0);
  });
});

describe("compile error paths", () => {
  it("compile-tokens reports a parse error", () => {
    expect(compileTokensCommand(file("broken.tokens", BROKEN_TOKENS), undefined)).toBe(1);
  });
  it("compile-tokens refuses validation errors without --force", () => {
    expect(compileTokensCommand(file("dup.tokens", DUP_TOKENS), undefined)).toBe(1);
  });
  it("compile-tokens compiles through validation errors with --force", () => {
    const out = join(dir, "dup-tokens.ts");
    expect(compileTokensCommand(file("dup.tokens", DUP_TOKENS), out, true)).toBe(0);
  });
  it("compile-grammar reports a parse error", () => {
    expect(compileGrammarCommand(file("broken.grammar", BROKEN_GRAMMAR), undefined)).toBe(1);
  });
});
