/// JSDoc parsing over the compiled grammar: the factory, the
/// throwing source one-shot, and its nullable twin. The tree is
/// rooted at `document`.
///
/// The input is the INTERIOR of a `/** ... */` block comment: the
/// caller is responsible for stripping the surrounding markers.
library;

import 'package:coding_adventures_jsdoc_lexer/jsdoc_lexer.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';

import '_grammar.dart';

/// Recursion-depth cap for the JSDoc [GrammarParser].
///
/// Mirrors the reference's measured `MAX_RULE_DEPTH` of 200. The one
/// recursion shape (parenthesised type expressions) degrades
/// gracefully past the cap: `unknown_tag`'s deliberate catch-all
/// sweeps up the too-deep sequence, so over-cap input still parses
/// (as an unstructured unknown tag) instead of erroring — 48 levels
/// keep a genuine `parenthesized_type` node, 49 degrade. Both
/// re-measured on this engine and pinned by test.
const int maxRuleDepth = 200;

/// Construct a JSDoc [GrammarParser] over [source]. The caller is
/// responsible for stripping the surrounding `/** */` markers; see
/// the library docs.
/// Throws [LexerError] when [source] does not lex (the reference
/// factory panics there too).
GrammarParser createJsdocParser(String source) {
  final tokens = tokenizeJsdoc(source);
  return GrammarParser(
    tokens,
    parserGrammar,
    options: const GrammarParserOptions(maxDepth: maxRuleDepth),
  );
}

/// Parse [source] into an [ASTNode] rooted at the `document` rule.
/// Throws [LexerError] on unrecognized input and [GrammarParseError]
/// on syntax errors (the reference returns a `String` error; Dart
/// lanes propagate the structured errors instead).
ASTNode parseJsdoc(String source) => createJsdocParser(source).parse();

/// Parse [source], returning `null` instead of throwing.
/// Mirrors the reference's `Result`-returning `parse_jsdoc` with
/// idiomatic Dart nullability (catch [LexerError] or
/// [GrammarParseError] for the reason).
ASTNode? tryParseJsdoc(String source) {
  try {
    return parseJsdoc(source);
  } on LexerError {
    return null;
  } on GrammarParseError {
    return null;
  }
}
