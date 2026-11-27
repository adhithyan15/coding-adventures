/// Java parsing over the compiled versioned grammars: version
/// resolution, the factory, and the one-shot entry point. The tree
/// is rooted at `program`.
library;

import 'package:coding_adventures_java_lexer/java_lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;

import '_grammar.dart';

export '_grammar.dart'
    show parserGrammarForVersion, supportedJavaParserVersions;

/// Recursion-depth cap for the Java [GrammarParser].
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
String resolveJavaParserVersion(String version) {
  if (supportedJavaParserVersions.contains(version)) {
    return version;
  }
  final valid = supportedJavaParserVersions.map((v) => '"$v"').join(', ');
  throw ArgumentError(
    "Unknown Java version '$version'. Valid values: $valid",
  );
}

/// Creates a [GrammarParser] wired to the [version] grammar and the
/// tokens of [source], with the recursion-depth guard enabled so
/// pathologically deep nesting fails cleanly instead of overflowing
/// the stack.
/// Throws [ArgumentError] for an unknown version and the lexer's
/// errors when [source] does not lex.
GrammarParser createJavaParser(String source, String version) {
  final resolved = resolveJavaParserVersion(version);
  final tokens = tokenizeJava(source, version: resolved);
  return GrammarParser(
    tokens,
    parserGrammarForVersion(resolved),
    options: const GrammarParserOptions(maxDepth: maxRuleDepth),
  );
}

/// Parses Java [source] text into an [ASTNode] rooted at `program`.
/// Throws [ArgumentError] for an unknown version, the lexer's errors
/// on unrecognized input, and [GrammarParseError] on syntax errors
/// or depth-cap trips (the reference wraps the latter in a
/// `'Java parse failed: …'` string; Dart lanes propagate the
/// structured errors instead).
ASTNode parseJava(String source, String version) =>
    createJavaParser(source, version).parse();
