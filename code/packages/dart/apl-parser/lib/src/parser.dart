/// APL parsing over the compiled grammar: the factory and the
/// throwing and nullable one-shots. The tree is rooted at `program`.
library;

import 'package:coding_adventures_apl_lexer/apl_lexer.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';

import '_grammar.dart';

/// Recursion-depth cap for the APL [GrammarParser], mirroring the
/// reference's measured `MAX_RULE_DEPTH` of 100: parenthesised
/// nesting parses cleanly up to 46 levels (47 trips the cap), and
/// flat dyadic chains up to 93 terms (94 trips it) — the chain shape
/// being the binding constraint the value was corrected against.
///
/// Both boundaries are one less than the reference's 47 and 94
/// (#22210). The cap counts rule frames the same way in both engines,
/// but they answer differently at the cap itself. At the boundary the
/// parser makes a speculative probe one rule deeper than the reading
/// that wins: it tries `function_atom` at the closing `)` (or at the
/// final newline of a chain), where it can never start.
///
/// - The Rust engine proves that such a probe fails (its FIRST set
///   excludes the current token) and answers "no match" without
///   refusing, so the reference still parses 47 levels.
/// - The Dart engine refuses the probe. Its refusal used to fail open
///   (an enclosing rule backtracked past it), which is why the old
///   measurement agreed with the reference. A refusal is now fatal,
///   so the probe fails the whole parse one level earlier.
const int maxRuleDepth = 100;

/// Creates a [GrammarParser] wired to the APL grammar and the tokens
/// of [source], with the recursion-depth guard enabled so
/// pathologically deep nesting fails cleanly instead of overflowing
/// the stack.
/// Throws [LexerError] when [source] does not lex (the reference
/// factory panics there too).
GrammarParser createAplParser(String source) {
  final tokens = tokenizeApl(source);
  return GrammarParser(
    tokens,
    parserGrammar,
    options: const GrammarParserOptions(maxDepth: maxRuleDepth),
  );
}

/// Parses APL source text into an [ASTNode] rooted at `program`.
/// Throws [LexerError] on unrecognized input and [GrammarParseError]
/// on syntax errors (the reference panics on both; Dart lanes
/// propagate the structured errors instead).
ASTNode parseApl(String source) => createAplParser(source).parse();

/// Parses APL source text, returning `null` instead of throwing.
/// Mirrors the reference's `Result`-returning `try_parse_apl` with
/// idiomatic Dart nullability (catch [LexerError] or
/// [GrammarParseError] for the reason).
ASTNode? tryParseApl(String source) {
  try {
    return parseApl(source);
  } on LexerError {
    return null;
  } on GrammarParseError {
    return null;
  }
}
