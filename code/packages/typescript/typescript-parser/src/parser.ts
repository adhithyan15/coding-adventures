/**
 * TypeScript Parser — parses TypeScript source code into ASTs using the grammar-driven approach.
 *
 * This module is a **thin wrapper** around the generic `GrammarParser` from the
 * `@coding-adventures/parser` package. It selects a precompiled TypeScript
 * `ParserGrammar` and delegates all parsing work to the generic engine.
 *
 * The TypeScript grammar extends the JavaScript grammar with:
 * - Type annotations (`: number`, `: string`, `: boolean`)
 * - Interface and type alias declarations
 * - Generic syntax
 * - All JavaScript grammar rules carry over (var_declaration, assignment, etc.)
 *
 * Version Support
 * ---------------
 *
 * This parser accepts the same version strings as `@coding-adventures/typescript-lexer`,
 * and the version picks BOTH halves of the pipeline: the lexer's token
 * grammar and the parser's rule grammar. They are compiled from a matching
 * pair of files (`ts5.8.tokens` and `ts5.8.grammar`), so the parser always
 * knows every token type its lexer can produce.
 *
 * | Version string  | Token grammar (lexer)   | Parser grammar (this module) |
 * |------------------|-------------------------|------------------------------|
 * | `"ts1.0"`        | `ts1.0.tokens`          | `./_grammar_ts1_0.js`        |
 * | `"ts2.0"`        | `ts2.0.tokens`          | `./_grammar_ts2_0.js`        |
 * | `"ts3.0"`        | `ts3.0.tokens`          | `./_grammar_ts3_0.js`        |
 * | `"ts4.0"`        | `ts4.0.tokens`          | `./_grammar_ts4_0.js`        |
 * | `"ts5.0"`        | `ts5.0.tokens`          | `./_grammar_ts5_0.js`        |
 * | `"ts5.8"`        | `ts5.8.tokens`          | `./_grammar_ts5_8.js`        |
 * | `undefined`/`""` | `typescript.tokens`     | `./_grammar.js` (generic)    |
 *
 * Why both halves must follow the version: until #21928 the version picked
 * only the lexer, and every version was parsed with the generic grammar.
 * The ts5.8 lexer splits `` `a${b}c` `` into `TEMPLATE_HEAD NAME
 * TEMPLATE_TAIL`, token types the generic grammar has never heard of, so
 * `parseTypescript("let x = `a${b}c`;", "ts5.8")` failed with
 * "Expected NUMBER or STRING ...". A token stream must be read by the
 * grammar written for it.
 *
 * The AST shape follows the version too. The generic grammar is a small
 * teaching grammar (`var_declaration`, `expression`, `term`, `factor`);
 * the versioned grammars follow the ECMAScript specification's names
 * (`lexical_declaration`, `variable_statement`, `assignment_expression`,
 * ...) and know the syntax of their release, so TypeScript 1.0 has no
 * `let` and only ts5.8 has template substitutions.
 *
 * When no version is supplied the generic grammars are used, which is
 * backwards-compatible with v0.1.x.
 *
 * Locating the Grammar
 * ---------------------
 *
 * Grammars are never read from disk at runtime. Each `.grammar` source
 * file under `code/grammars/typescript/` is compiled ahead of time into a
 * sibling `_grammar*.ts` module (`grammar-tools compile-grammar`) that
 * embeds the `ParserGrammar` as a native TypeScript object literal, and
 * this module imports every one of them statically. That keeps the package
 * self-contained (a published npm package never reaches outside its own
 * directory), lets the bundler and type checker see every grammar, and
 * avoids file I/O and re-parsing on every call.
 */

import { GrammarParser } from "@coding-adventures/parser";
import type { ASTNode } from "@coding-adventures/parser";
import type { ParserGrammar } from "@coding-adventures/grammar-tools";
import { tokenizeTypescript } from "@coding-adventures/typescript-lexer";

import { PARSER_GRAMMAR as GENERIC } from "./_grammar.js";
import { PARSER_GRAMMAR as TS1_0 } from "./_grammar_ts1_0.js";
import { PARSER_GRAMMAR as TS2_0 } from "./_grammar_ts2_0.js";
import { PARSER_GRAMMAR as TS3_0 } from "./_grammar_ts3_0.js";
import { PARSER_GRAMMAR as TS4_0 } from "./_grammar_ts4_0.js";
import { PARSER_GRAMMAR as TS5_0 } from "./_grammar_ts5_0.js";
import { PARSER_GRAMMAR as TS5_8 } from "./_grammar_ts5_8.js";

/**
 * The compiled parser grammar for each TypeScript version, keyed exactly as
 * `tokenizeTypescript` keys its token grammars.
 *
 * A `Map`, not a plain object: the key comes from the caller, and a plain
 * object would answer `"constructor"` or `"__proto__"` with something from
 * `Object.prototype` instead of "unknown version".
 */
const VERSIONED_GRAMMARS: ReadonlyMap<string, ParserGrammar> = new Map([
  ["ts1.0", TS1_0],
  ["ts2.0", TS2_0],
  ["ts3.0", TS3_0],
  ["ts4.0", TS4_0],
  ["ts5.0", TS5_0],
  ["ts5.8", TS5_8],
]);

/**
 * Resolve the compiled `ParserGrammar` for a version.
 *
 * @param version - A TypeScript version string such as `"ts5.8"`, or
 *   `undefined`/`""` for the generic grammar.
 * @throws Error if `version` is a non-empty string that names no version.
 */
function resolveParserGrammar(version?: string): ParserGrammar {
  if (!version) {
    return GENERIC;
  }

  const grammar = VERSIONED_GRAMMARS.get(version);
  if (grammar === undefined) {
    throw new Error(
      `Unknown TypeScript version "${version}". ` +
        `Valid values: ${[...VERSIONED_GRAMMARS.keys()].join(", ")}`
    );
  }

  return grammar;
}

/**
 * Parse TypeScript source code and return an AST.
 *
 * @param source  - The TypeScript source code to parse.
 * @param version - Optional TypeScript version (e.g. `"ts5.8"`). It selects
 *   both the lexer's token grammar and the parser grammar for that release.
 *   When omitted (or the empty string) the generic grammars are used —
 *   backwards-compatible with v0.1.x.
 * @returns An ASTNode representing the parse tree, with `ruleName` of `"program"`.
 * @throws Error for an unknown version, before any lexing.
 * @throws GrammarParseError (from `@coding-adventures/parser`) for source
 *   that does not parse, including input nested deeper than the parser's
 *   depth limit (`depthExceeded: true`).
 *
 * @example
 *     // Generic (backwards-compatible)
 *     const ast = parseTypescript("let x = 1 + 2;");
 *
 *     // TypeScript 5.8: its lexer and its grammar
 *     const ast = parseTypescript("let x = `a${b}c`;", "ts5.8");
 *     console.log(ast.ruleName); // "program"
 */
export function parseTypescript(source: string, version?: string): ASTNode {
  // Resolve the grammar first, so an unknown version is refused here,
  // in this module's words, before any work is done.
  const grammar = resolveParserGrammar(version);
  const tokens = tokenizeTypescript(source, version);
  const parser = new GrammarParser(tokens, grammar);
  return parser.parse();
}
