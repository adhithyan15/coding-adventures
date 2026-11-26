/// Haskell parsing over the compiled versioned grammars: version
/// resolution, the factory, and the one-shot entry point. The tree
/// is rooted at `file`.
library;

import 'package:coding_adventures_haskell_lexer/haskell_lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;

import '_grammar.dart';

export '_grammar.dart'
    show parserGrammarForVersion, supportedHaskellParserVersions;

/// Recursion-depth cap for the Haskell [GrammarParser].
///
/// Mirrors the reference's measured `MAX_RULE_DEPTH` of 180: deep
/// recursion through `parse_rule` can overflow the native thread
/// stack — an uncatchable process abort — so the guard trips first
/// and deeply-nested input fails cleanly instead.
const int maxRuleDepth = 180;

/// Resolves [version] to a supported version, throwing an
/// [ArgumentError] carrying the reference's exact message for
/// anything else (the reference returns `Err(String)` there
/// instead).
String resolveHaskellParserVersion(String version) {
  if (supportedHaskellParserVersions.contains(version)) {
    return version;
  }
  final valid = supportedHaskellParserVersions.map((v) => '"$v"').join(', ');
  throw ArgumentError(
    "Unknown Haskell version '$version'. Valid values: $valid",
  );
}

/// Creates a [GrammarParser] wired to the [version] grammar and the
/// tokens of [source], with the recursion-depth guard enabled so
/// pathologically deep nesting fails cleanly instead of overflowing
/// the stack.
/// Throws [ArgumentError] for an unknown version and [LexerError]
/// when [source] does not lex.
GrammarParser createHaskellParser(String source, String version) {
  final resolved = resolveHaskellParserVersion(version);
  final tokens = tokenizeHaskell(source, resolved);
  return GrammarParser(
    tokens,
    parserGrammarForVersion(resolved),
    options: const GrammarParserOptions(maxDepth: maxRuleDepth),
  );
}

/// Parses Haskell [source] text into an [ASTNode] rooted at `file`.
/// Throws [ArgumentError] for an unknown version, [LexerError] on
/// unrecognized input, and [GrammarParseError] on syntax errors or
/// depth-cap trips (the reference wraps the latter in a
/// `'Haskell parse failed: …'` string; Dart lanes propagate the
/// structured errors instead).
ASTNode parseHaskell(String source, String version) =>
    createHaskellParser(source, version).parse();
