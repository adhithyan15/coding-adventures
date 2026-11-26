/// FLOW-MATIC parsing over the compiled grammar: the factory,
/// the throwing source one-shot, and its nullable twin. The tree is
/// rooted at `program`.
library;

import 'package:coding_adventures_flow_matic_lexer/flow_matic_lexer.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';

import '_grammar.dart';

/// Recursion-depth cap for the FLOW-MATIC [GrammarParser].
///
/// Set to the shared crate's generic default of 128 for
/// defense-in-depth and consistency (the Dart engine exposes no
/// named default, so the value is spelled out): this grammar has no
/// recursive shape at all (`program = {statement} [program_end]`
/// with flat clauses — no rule-reference cycle anywhere), so depth
/// cannot grow past a small constant per statement regardless of
/// input size, and the cap can never reject a legitimate program.
const int maxRuleDepth = 128;

/// Creates a [GrammarParser] wired to the FLOW-MATIC grammar and
/// tokens, ready to call `.parse()`. Uses the throwing tokenizer;
/// for the fully fallible path use [tryParseFlowMatic].
/// Throws [LexerError] when [source] does not lex (the reference
/// factory panics there too).
GrammarParser createFlowMaticParser(String source) {
  final tokens = tokenizeFlowMatic(source);
  return GrammarParser(
    tokens,
    parserGrammar,
    options: const GrammarParserOptions(maxDepth: maxRuleDepth),
  );
}

/// Parse FLOW-MATIC [source] into an [ASTNode] CST rooted at
/// `program`.
/// Throws [LexerError] on unrecognized input and [GrammarParseError]
/// on syntax errors (the reference panics via its fallible twin;
/// Dart lanes propagate the structured errors instead, so this
/// parses directly rather than discarding the reason through a
/// nullable round-trip).
ASTNode parseFlowMatic(String source) => createFlowMaticParser(source).parse();

/// Parse FLOW-MATIC [source], returning `null` on failure instead
/// of throwing. The truly fallible path — a *lexical* error becomes
/// `null` too (it routes through [tryTokenizeFlowMatic], not the
/// throwing tokenizer that [createFlowMaticParser] uses), mirroring
/// the reference's `Result`-returning `try_parse_flow_matic` with
/// idiomatic Dart nullability (catch [LexerError] or
/// [GrammarParseError] for the reason).
ASTNode? tryParseFlowMatic(String source) {
  final tokens = tryTokenizeFlowMatic(source);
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
