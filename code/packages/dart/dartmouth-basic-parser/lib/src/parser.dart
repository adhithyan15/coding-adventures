/// Dartmouth BASIC parsing over the compiled grammar: the
/// factory, the throwing source one-shot, and its nullable twin.
/// The tree is rooted at `program`.
library;

import 'package:coding_adventures_dartmouth_basic_lexer/dartmouth_basic_lexer.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';

import '_grammar.dart';

/// Recursion-depth cap for the Dartmouth BASIC [GrammarParser].
///
/// Mirrors the reference's independently measured `MAX_RULE_DEPTH`
/// of 120: paren/function-call nesting trips at 23 levels, `power`
/// chains at 112, and array-index nesting at 19 — all re-measured on
/// this engine and pinned by test — instead of overflowing the
/// stack.
const int maxRuleDepth = 120;

/// Creates a [GrammarParser] configured for Dartmouth BASIC source
/// text, with the recursion-depth guard enabled so pathologically
/// deep nesting fails cleanly instead of overflowing the stack.
/// Throws [LexerError] when [source] does not lex (the reference
/// factory panics there too).
GrammarParser createDartmouthBasicParser(String source) {
  final tokens = tokenizeDartmouthBasic(source);
  return GrammarParser(
    tokens,
    parserGrammar,
    options: const GrammarParserOptions(maxDepth: maxRuleDepth),
  );
}

/// Parse Dartmouth BASIC source text into an AST rooted at
/// `program`.
///
/// The children are `line` nodes, each containing a LINE_NUM, an
/// optional `statement`, and a NEWLINE.
/// Throws [LexerError] on unrecognized input and [GrammarParseError]
/// on syntax errors or depth-cap trips (the reference panics with
/// the message; Dart lanes propagate the structured errors instead).
ASTNode parseDartmouthBasic(String source) =>
    createDartmouthBasicParser(source).parse();

/// Parse Dartmouth BASIC source text, returning `null` instead of
/// throwing. Mirrors the throwing [parseDartmouthBasic] with
/// idiomatic Dart nullability (catch [LexerError] or
/// [GrammarParseError] for the reason). The reference exposes no
/// `Result`-returning twin (its depth tests call the factory
/// directly); this twin exists for lane API consistency.
ASTNode? tryParseDartmouthBasic(String source) {
  try {
    return parseDartmouthBasic(source);
  } on LexerError {
    return null;
  } on GrammarParseError {
    return null;
  }
}
