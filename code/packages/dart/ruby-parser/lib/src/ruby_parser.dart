/// Legacy Ruby frontend: the hand-written lexer plus the unversioned
/// `ruby.grammar`, for callers that have not moved to a release.
library;

import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart';

import '_grammar.dart';

/// Recursion-depth cap for the Ruby [GrammarParser].
///
/// Measured directly (binary search over candidate caps against a
/// fixed 5000-level adversarial `x = (((...1...)))` input): safe at
/// 263, crashes at 264 on a default-~2MiB-stack worker. Set to 180,
/// about 32% below that floor.
const int maxRuleDepth = 180;

/// Default Ruby era for the parser.
///
/// "3.0" is the floor for "modern Ruby" — every 2.x and 3.0 lexer
/// fusion is on; without this, `->(x) { x }` would lex as `-`, `>`,
/// ... and never match the `lambda_literal` rule.
const String defaultRubyEra = '3.0';

/// Build the Ruby parser while preserving lexical failures as
/// diagnostics. Throws a [String] message when lexing fails.
GrammarParser tryCreateRubyParser(String source) {
  final List<Token> tokens;
  try {
    tokens = tokenizeRubyForVersion(source, defaultRubyEra);
  } on RubyLexError catch (e) {
    throw e.toString();
  }
  return GrammarParser(tokens, unversionedParserGrammar(),
      options: GrammarParserOptions(maxDepth: maxRuleDepth));
}

/// Build the Ruby parser, throwing a [StateError] when lexing fails.
GrammarParser createRubyParser(String source) {
  try {
    return tryCreateRubyParser(source);
  } on String catch (e) {
    throw StateError('ruby lexer failed while creating the parser: "$e"');
  }
}

/// Parse Ruby source into an AST, throwing a [StateError] when the
/// parse fails.
ASTNode parseRuby(String source) {
  final parser = createRubyParser(source);
  try {
    return parser.parse();
  } on GrammarParseError catch (e) {
    throw StateError('Ruby parse failed: $e');
  }
}
