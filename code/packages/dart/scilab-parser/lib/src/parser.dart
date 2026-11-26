/// Scilab parsing over the compiled grammar: the factory, the
/// throwing source one-shot, and its nullable twin. The tree is
/// rooted at `program`.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_scilab_lexer/scilab_lexer.dart';

import '_grammar.dart';

/// Recursion-depth cap for the Scilab [GrammarParser].
///
/// Mirrors the reference's independently measured `MAX_RULE_DEPTH`
/// of 125: the seven recursion shapes (parens, power chains,
/// nested `if`s, matrix literals, chained assignment, nested calls,
/// unary chains) trip the cap at 8, 54, 28, 7, 109, 7, and 108
/// levels respectively — re-measured on this engine and pinned by
/// test — instead of overflowing the stack.
const int maxRuleDepth = 125;

/// Builds a [GrammarParser] wired to the Scilab grammar for the
/// already-tokenized [tokens], with the recursion-depth guard
/// enabled. The ONE place that constructs a capped Scilab
/// [GrammarParser] — [createScilabParser] and [tryParseScilab] both
/// funnel through this, so a future change to the cap (or to how
/// the parser is wired up) can never miss one of the two call
/// sites.
GrammarParser _cappedScilabParser(List<Token> tokens) => GrammarParser(
      tokens,
      parserGrammar,
      options: const GrammarParserOptions(maxDepth: maxRuleDepth),
    );

/// Creates a [GrammarParser] wired to the Scilab grammar and the
/// tokens of [source], with the recursion-depth guard enabled so
/// pathologically deep nesting fails cleanly instead of overflowing
/// the stack.
/// Throws [LexerError] when [source] does not lex (the reference
/// factory panics there too).
GrammarParser createScilabParser(String source) =>
    _cappedScilabParser(tokenizeScilab(source));

/// Parses Scilab source text into an [ASTNode] rooted at `program`.
/// Throws [LexerError] on unrecognized input and [GrammarParseError]
/// on syntax errors or depth-cap trips (the reference panics with
/// the message; Dart lanes propagate the structured errors instead).
ASTNode parseScilab(String source) => createScilabParser(source).parse();

/// Parses Scilab source text, returning `null` instead of throwing.
/// The fully fallible path — a lexical error becomes `null` too (it
/// routes through [tryTokenizeScilab], not the throwing tokenizer
/// that [createScilabParser] uses), mirroring the reference's
/// `Result`-returning `try_parse_scilab` with idiomatic Dart
/// nullability (catch [LexerError] or [GrammarParseError] for the
/// reason).
ASTNode? tryParseScilab(String source) {
  final tokens = tryTokenizeScilab(source);
  if (tokens == null) return null;
  try {
    return _cappedScilabParser(tokens).parse();
  } on GrammarParseError {
    return null;
  }
}
