/// C# parsing over the compiled versioned grammars: version
/// resolution, the factory, and the one-shot entry point. The tree
/// is rooted at `compilation_unit`.
library;

import 'package:coding_adventures_csharp_lexer/csharp_lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;

import '_grammar.dart';

export '_grammar.dart'
    show parserGrammarForVersion, supportedCSharpParserVersions;

/// Recursion-depth cap for the C# [GrammarParser].
///
/// Mirrors the reference's measured `MAX_RULE_DEPTH` of 190. C#'s
/// real expression precedence cascade is dozens of named rules deep
/// per nesting level, far longer than simpler grammars — the shared
/// engine default would already refuse ordinary hand-writable
/// nesting. Deep recursion can overflow the native thread stack (an
/// uncatchable process abort), so the guard trips first and
/// deeply-nested input fails cleanly instead.
const int maxRuleDepth = 190;

/// Resolves [version] to a supported version, throwing an
/// [ArgumentError] carrying the reference's exact message for
/// anything else (the reference returns `Err(String)` there
/// instead).
String resolveCSharpParserVersion(String version) {
  if (supportedCSharpParserVersions.contains(version)) {
    return version;
  }
  final valid = supportedCSharpParserVersions.map((v) => '"$v"').join(', ');
  throw ArgumentError(
    "Unknown C# version '$version'. Valid values: $valid",
  );
}

/// Creates a [GrammarParser] wired to the [version] grammar and the
/// tokens of [source], with the recursion-depth guard enabled so
/// pathologically deep nesting fails cleanly instead of overflowing
/// the stack.
/// Throws [ArgumentError] for an unknown version and the lexer's
/// errors when [source] does not lex.
GrammarParser createCSharpParser(String source, String version) {
  final resolved = resolveCSharpParserVersion(version);
  final tokens = tokenizeCSharp(source, version: resolved);
  return GrammarParser(
    tokens,
    parserGrammarForVersion(resolved),
    options: const GrammarParserOptions(maxDepth: maxRuleDepth),
  );
}

/// Parses C# [source] text into an [ASTNode] rooted at
/// `compilation_unit`.
/// Throws [ArgumentError] for an unknown version, the lexer's errors
/// on unrecognized input, and [GrammarParseError] on syntax errors
/// or depth-cap trips (the reference wraps the latter in a
/// `'C# parse failed: …'` string; Dart lanes propagate the
/// structured errors instead).
ASTNode parseCSharp(String source, String version) =>
    createCSharpParser(source, version).parse();
