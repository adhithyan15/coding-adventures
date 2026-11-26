/// Q parsing over the compiled grammar: the factory, the
/// throwing source one-shot, and its nullable twin. The tree is
/// rooted at `program`.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_q_lexer/q_lexer.dart';

import '_grammar.dart';

/// Recursion-depth cap for the Q [GrammarParser].
///
/// Mirrors the reference's independently measured `MAX_RULE_DEPTH`
/// of 32: parenthesised nesting trips at 14 levels, a flat dyadic
/// chain at 27 terms, and nested function-literal bodies at 5 levels
/// — all re-measured on this engine and pinned by test — instead of
/// overflowing the stack.
const int maxRuleDepth = 32;

/// Creates a [GrammarParser] wired to the Q grammar and the tokens
/// of [source], with the recursion-depth guard enabled so
/// pathologically deep nesting fails cleanly instead of overflowing
/// the stack.
/// Throws [LexerError] when [source] does not lex (the reference
/// factory panics there too).
GrammarParser createQParser(String source) {
  final tokens = tokenizeQ(source);
  return GrammarParser(
    tokens,
    parserGrammar,
    options: const GrammarParserOptions(maxDepth: maxRuleDepth),
  );
}

/// Parse Q source into a syntax tree rooted at the `program` rule.
/// Throws [LexerError] on unrecognized input and [GrammarParseError]
/// on syntax errors or depth-cap trips (the reference panics with
/// the message; Dart lanes propagate the structured errors instead).
ASTNode parseQ(String source) => createQParser(source).parse();

/// Parse Q source, returning `null` instead of throwing.
/// The fully fallible path — a lexical error becomes `null` too (it
/// routes through [tryTokenizeQ], not the throwing tokenizer that
/// [createQParser] uses), mirroring the reference's
/// `Result`-returning `try_parse_q` with idiomatic Dart nullability
/// (catch [LexerError] or [GrammarParseError] for the reason).
ASTNode? tryParseQ(String source) {
  final tokens = tryTokenizeQ(source);
  if (tokens == null) return null;
  try {
    return GrammarParser(
      tokens,
      parserGrammar,
      options: const GrammarParserOptions(maxDepth: maxRuleDepth),
    ).parse();
  } on GrammarParseError {
    return null;
  }
}
