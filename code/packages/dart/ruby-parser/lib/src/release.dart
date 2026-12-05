/// Release-selected Ruby frontend (LANG84).
library;

import 'dart:convert';

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_ruby_lexer/ruby_lexer.dart'
    show tokenGrammarForRelease, grammarClassForRelease;

import '_grammar.dart';
import 'ruby_parser.dart' as legacy;

/// The release used when a caller names none. It is an exact inventory ID.
const String defaultRelease = '3.3.6';

/// Default source budget for untrusted programs (LANG84 C5).
const int defaultMaxSourceBytes = 64 * 1024;

/// Ceiling a trusted caller may raise the source budget to (LANG84 C5).
const int maxTrustedSourceBytes = 1024 * 1024;

/// Default token budget for untrusted programs (LANG84 C5).
const int defaultMaxTokens = 16 * 1024;

/// Ceiling a trusted caller may raise the token budget to.
const int maxTrustedTokens = 256 * 1024;

/// Upper bound for one release ID; longer requests are rejected before
/// any lookup so a hostile string cannot be echoed back at length.
const int _maxReleaseIdBytes = 64;

/// Limits applied to one parse. The default constructor is the
/// untrusted profile.
class FrontendBudgets {
  const FrontendBudgets({
    this.maxSourceBytes = defaultMaxSourceBytes,
    this.maxRuleDepth = legacy.maxRuleDepth,
    this.maxTokens = defaultMaxTokens,
  });

  /// Source size in bytes, checked before lexing. Values above
  /// [maxTrustedSourceBytes] are clamped to it.
  final int maxSourceBytes;

  /// Parser recursion cap. Values above [maxRuleDepth] are clamped to
  /// it: a deeper cap could overflow the native stack.
  final int maxRuleDepth;

  /// Token count, checked after lexing and before parsing. Values
  /// above [maxTrustedTokens] are clamped.
  final int maxTokens;

  /// The untrusted profile.
  static const FrontendBudgets untrusted = FrontendBudgets();

  int get _sourceLimit => maxSourceBytes < maxTrustedSourceBytes
      ? maxSourceBytes
      : maxTrustedSourceBytes;

  int get _tokenLimit =>
      maxTokens < maxTrustedTokens ? maxTokens : maxTrustedTokens;

  int get _depthLimit =>
      maxRuleDepth < legacy.maxRuleDepth ? maxRuleDepth : legacy.maxRuleDepth;

  @override
  bool operator ==(Object other) =>
      other is FrontendBudgets &&
      other.maxSourceBytes == maxSourceBytes &&
      other.maxRuleDepth == maxRuleDepth &&
      other.maxTokens == maxTokens;

  @override
  int get hashCode => Object.hash(maxSourceBytes, maxRuleDepth, maxTokens);

  @override
  String toString() =>
      'FrontendBudgets(source: $maxSourceBytes, depth: $maxRuleDepth, tokens: $maxTokens)';
}

/// Every way a release-selected parse can fail.
sealed class RubyFrontendError implements Exception {
  const RubyFrontendError();
}

/// The ID is not a row of `code/grammars/ruby/releases.csv`.
final class RubyUnknownRelease extends RubyFrontendError {
  const RubyUnknownRelease(
      {required this.requested, required this.suggestions});

  /// The request, truncated and with control characters escaped.
  final String requested;

  /// Up to five inventory IDs sharing the longest prefix.
  final List<String> suggestions;

  @override
  bool operator ==(Object other) =>
      other is RubyUnknownRelease &&
      other.requested == requested &&
      _stringListsEqual(other.suggestions, suggestions);

  @override
  int get hashCode => Object.hash(requested, Object.hashAll(suggestions));

  @override
  String toString() {
    final buf = StringBuffer('unknown Ruby release ${debugQuote(requested)}');
    if (suggestions.isNotEmpty) {
      buf.write(' (did you mean ${suggestions.join(', ')}?)');
    }
    return buf.toString();
  }
}

/// The row exists but has no pair yet.
final class RubyReleaseNotAvailable extends RubyFrontendError {
  const RubyReleaseNotAvailable({required this.release, required this.stage});

  /// The inventory ID.
  final String release;

  /// The row's `grammar_stage`, or why its table is missing.
  final String stage;

  @override
  bool operator ==(Object other) =>
      other is RubyReleaseNotAvailable &&
      other.release == release &&
      other.stage == stage;

  @override
  int get hashCode => Object.hash(release, stage);

  @override
  String toString() =>
      'Ruby $release has no grammar pair yet (grammar_stage $stage)';
}

/// A C5 budget was exceeded.
final class RubyBudgetExceeded extends RubyFrontendError {
  const RubyBudgetExceeded(
      {required this.release, required this.which, required this.limit});

  /// The release the parse ran against.
  final String release;

  /// Which budget (`source bytes`, `tokens`, `parser rule depth`).
  final String which;

  /// Its limit.
  final int limit;

  @override
  bool operator ==(Object other) =>
      other is RubyBudgetExceeded &&
      other.release == release &&
      other.which == which &&
      other.limit == limit;

  @override
  int get hashCode => Object.hash(release, which, limit);

  @override
  String toString() => 'Ruby $release: $which exceeds the limit of $limit';
}

/// No token pattern of the release's `.tokens` matches here.
final class RubyLexError extends RubyFrontendError {
  const RubyLexError(
      {required this.release,
      required this.line,
      required this.column,
      required this.message});

  /// The release the parse ran against.
  final String release;

  /// 1-based line and column.
  final int line;
  final int column;

  /// The lexer message.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is RubyLexError &&
      other.release == release &&
      other.line == line &&
      other.column == column &&
      other.message == message;

  @override
  int get hashCode => Object.hash(release, line, column, message);

  @override
  String toString() => 'Ruby $release lex error at $line:$column: $message';
}

/// The release's `.grammar` rejects the token stream.
final class RubyParseError extends RubyFrontendError {
  const RubyParseError(
      {required this.release,
      required this.line,
      required this.column,
      required this.message});

  /// The release the parse ran against.
  final String release;

  /// 1-based line and column.
  final int line;
  final int column;

  /// The parser message.
  final String message;

  @override
  bool operator ==(Object other) =>
      other is RubyParseError &&
      other.release == release &&
      other.line == line &&
      other.column == column &&
      other.message == message;

  @override
  int get hashCode => Object.hash(release, line, column, message);

  @override
  String toString() => 'Ruby $release parse error at $line:$column: $message';
}

bool _stringListsEqual(List<String> a, List<String> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// A parse tree together with the release that produced it.
class RubyParse {
  const RubyParse({required this.release, required this.ast});

  /// The exact inventory ID that produced the tree.
  final String release;

  /// The parse tree.
  final ASTNode ast;
}

/// Releases with a pair, in inventory order.
List<String> supportedParserReleases() => parserSupportedReleases;

/// The deduplicated table modules `(tokens, grammar)` a release
/// compiles to, or null for a release with no pair.
(String, String)? releaseGrammarClasses(String release) {
  final tokens = grammarClassForRelease(release);
  final grammar = parserGrammarClassForRelease(release);
  if (tokens == null || grammar == null) {
    return null;
  }
  return (tokens, grammar);
}

/// The compiled parser grammar of one paired release, or null.
ParserGrammar? releaseParserGrammar(String release) =>
    parserGrammarForRelease(release);

/// Resolve a request to the exact inventory ID whose pair will be used.
String resolveRubyRelease(String? release) {
  final requested = release ?? defaultRelease;
  if (utf8.encode(requested).length > _maxReleaseIdBytes) {
    throw RubyUnknownRelease(
        requested:
            '${escapeDebug(_truncate(requested, _maxReleaseIdBytes))}...',
        suggestions: const []);
  }
  for (final id in parserSupportedReleases) {
    if (id == requested) {
      return id;
    }
  }
  for (final row in parserInventory) {
    if (row.$1 == requested) {
      throw RubyReleaseNotAvailable(release: row.$1, stage: row.$2);
    }
  }
  throw RubyUnknownRelease(
      requested: escapeDebug(requested), suggestions: _suggestions(requested));
}

/// Lex [source] with exactly one release's `.tokens`.
(String, List<Token>) tokenizeRubyAt(
    String source, String? release, FrontendBudgets budgets) {
  final resolved = resolveRubyRelease(release);
  final limit = budgets._sourceLimit;
  if (utf8.encode(source).length > limit) {
    throw RubyBudgetExceeded(
        release: resolved, which: 'source bytes', limit: limit);
  }
  final grammar = tokenGrammarForRelease(resolved);
  if (grammar == null) {
    // coverage:ignore-start
    // Unreachable in a correct tree: every paired release ships both
    // tables (proven by the per-release probe tests). Kept to report
    // a regeneration bug instead of papering over it.
    throw RubyReleaseNotAvailable(
        release: resolved,
        stage: 'token table missing (regenerate ruby-lexer)');
    // coverage:ignore-end
  }
  final List<Token> tokens;
  try {
    tokens = GrammarLexer(source, grammar).tokenize();
  } on LexerError catch (e) {
    throw RubyLexError(
        release: resolved, line: e.line, column: e.column, message: e.message);
  }
  final tokenLimit = budgets._tokenLimit;
  if (tokens.length > tokenLimit) {
    throw RubyBudgetExceeded(
        release: resolved, which: 'tokens', limit: tokenLimit);
  }
  return (resolved, tokens);
}

/// Lex and parse [source] with exactly one release's pair.
RubyParse parseRubyAt(String source, String? release, FrontendBudgets budgets) {
  final (resolved, tokens) = tokenizeRubyAt(source, release, budgets);
  final grammar = releaseParserGrammar(resolved);
  if (grammar == null) {
    // coverage:ignore-start
    // Unreachable in a correct tree: every paired release ships both
    // tables (proven by the per-release probe tests).
    throw RubyReleaseNotAvailable(
        release: resolved,
        stage: 'parser table missing (regenerate ruby-parser)');
    // coverage:ignore-end
  }
  final depth = budgets._depthLimit;
  late final ASTNode ast;
  try {
    ast = GrammarParser(tokens, grammar,
            options: GrammarParserOptions(maxDepth: depth))
        .parse();
  } on GrammarParseError catch (e) {
    // The parser reports its depth guard as an ordinary error: either
    // its dedicated message, or (when an enclosing optional or
    // repetition backtracked past the refusal) a furthest-failure
    // message whose expected terminal is the guard's marker. Both
    // are the budget, not a syntax error.
    if (e.message.startsWith('input nests deeper than the supported limit') ||
        e.message.contains('input within the supported nesting limit')) {
      throw RubyBudgetExceeded(
          release: resolved, which: 'parser rule depth', limit: depth);
    }
    // The token is absent only for the engine-internal empty-grammar
    // error, unreachable with compiled grammars; default to 1:1.
    final token = e.token;
    throw RubyParseError(
        release: resolved,
        line: token?.line ?? 1,
        column: token?.column ?? 1,
        message: e.message);
  }
  return RubyParse(release: resolved, ast: ast);
}

/// Up to five inventory IDs sharing the longest byte-prefix with
/// [requested] (inventory order). Empty when nothing shares a byte.
List<String> _suggestions(String requested) {
  int common(String id) {
    final a = utf8.encode(id);
    final b = utf8.encode(requested);
    var n = 0;
    while (n < a.length && n < b.length && a[n] == b[n]) {
      n++;
    }
    return n;
  }

  var best = 0;
  for (final row in parserInventory) {
    final n = common(row.$1);
    if (n > best) {
      best = n;
    }
  }
  if (best == 0) {
    return const [];
  }
  final out = <String>[];
  for (final row in parserInventory) {
    if (common(row.$1) == best) {
      out.add(row.$1);
      if (out.length == 5) {
        break;
      }
    }
  }
  return out;
}

/// Truncates [text] to [max] UTF-8 bytes at a rune boundary.
String _truncate(String text, int max) {
  var bytes = 0;
  final out = StringBuffer();
  for (final rune in text.runes) {
    final width = rune < 0x80
        ? 1
        : rune < 0x800
            ? 2
            : rune < 0x10000
                ? 3
                : 4;
    if (bytes + width > max) {
      break;
    }
    bytes += width;
    out.writeCharCode(rune);
  }
  return out.toString();
}
