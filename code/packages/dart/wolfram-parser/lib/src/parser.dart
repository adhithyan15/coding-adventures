/// Wolfram parsing over the compiled grammar: the factory, the
/// throwing source one-shot, and its nullable twin. The tree is
/// rooted at `program`.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_wolfram_lexer/wolfram_lexer.dart';

import '_grammar.dart';

/// Recursion-depth cap for the Wolfram [GrammarParser].
///
/// DELIBERATELY SMALLER than the reference's 2000 — measured fresh
/// on this platform instead of copied. The reference calibrates for
/// an enlarged-stack deployment (512 MiB worker thread); on the Dart
/// VM, 98 levels (≈1960 rule frames, ≈6500 Dart frames) overflow the
/// isolate stack with an UNCAUGHT `Stack Overflow` (verified: the
/// probe process dies with exit 255, no catchable error). Binary
/// search over candidate caps against 5000-deep paren nesting, one
/// subprocess per point (a crash kills the process, so the harness
/// must live outside it), puts the Dart crash floor at ~1860 rule
/// frames (stable across repeated trials). 1300 sits ~30% below it
/// (family margin convention), tripping cleanly with a
/// [GrammarParseError] long before stack pressure matters — the
/// reference's own sanctioned fallback ("explicitly tighten the cap
/// itself ... in exchange for bare-thread safety"). Real-nesting
/// headroom at 1300 is re-measured below and pinned by test; it
/// still covers the reference consumer's tested 40-level case with
/// margin to spare.
const int maxRuleDepth = 1300;

/// Creates a [GrammarParser] wired to the Wolfram grammar and the
/// tokens of [source], with the recursion-depth guard enabled so
/// pathologically deep nesting fails cleanly instead of overflowing
/// the stack.
/// Throws [LexerError] when [source] does not lex (the reference
/// factory panics there too).
GrammarParser createWolframParser(String source) {
  final tokens = tokenizeWolfram(source);
  return GrammarParser(
    tokens,
    parserGrammar,
    options: const GrammarParserOptions(maxDepth: maxRuleDepth),
  );
}

/// Parse Wolfram source text into an [ASTNode] rooted at `program`.
/// Throws [LexerError] on unrecognized input and [GrammarParseError]
/// on syntax errors or depth-cap trips (the reference panics with
/// the message; Dart lanes propagate the structured errors instead).
ASTNode parseWolfram(String source) => createWolframParser(source).parse();

/// Parse Wolfram source text, returning `null` instead of throwing.
/// The fully fallible path — a lexical error becomes `null` too (it
/// routes through [tryTokenizeWolfram], not the throwing tokenizer
/// that [createWolframParser] uses), mirroring the reference's
/// `Result`-returning `try_parse_wolfram` with idiomatic Dart
/// nullability (catch [LexerError] or [GrammarParseError] for the
/// reason).
ASTNode? tryParseWolfram(String source) {
  final tokens = tryTokenizeWolfram(source);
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
