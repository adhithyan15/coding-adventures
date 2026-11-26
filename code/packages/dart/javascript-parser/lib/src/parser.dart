/// The public entry points: source text → token stream →
/// CST, plus the typed-program bridge, the bounded-CST pipeline,
/// and correlation-vector plumbing.
library;

import 'package:coding_adventures_correlation_vector/correlation_vector.dart';
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_javascript_ast/javascript_ast.dart' as jsast;
import 'package:coding_adventures_javascript_lexer/javascript_lexer.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart' hide Program;

import '_grammar.dart' as grammar_data;
import 'asi.dart' as asi;
import 'bridge.dart' show BridgeError, grammarToProgram;
import 'early_errors.dart' show EarlyError, checkEarlyErrors;

/// Typed default version. New code should prefer this over the
/// string form.
const EsVersion defaultEsVersion = EsVersion.es2025;

/// Every version string the string entry points accept.
List<String> get supportedVersions => grammar_data.supportedParserVersions;

/// Parse JavaScript source and return a fully typed
/// [jsast.Program] AST.
///
/// Throws [UnknownJavascriptVersion] for a bad version string,
/// [LexerError] / [GrammarParseError] for malformed JavaScript, and
/// [BridgeError] for Phase 2+ syntax not yet in the typed AST (callers
/// that handle this gracefully match
/// [BridgeError.isUnsupportedSyntax] and fall back to
/// WHITESPACE_ONLY / identity output).
jsast.Program parseJavascriptProgram(String source, EsVersion version) {
  final node = parseJavascriptTyped(source, version);
  return grammarToProgram(node, version);
}

/// Parse JavaScript to the post-ASI parse tree (CST), with the bounds
/// the IIR compiler relies on: STAR_STAR tokens refused before
/// parsing, ASI applied, flat-chain spines width-bounded.
///
/// Throws [LexerError], [GrammarParseError] (wrapped with context),
/// or [ChainSpineError].
ASTNode parseJavascriptCstBounded(String source, EsVersion version) {
  final tokens = tokenizeJavascriptTyped(source, version);
  if (tokens
      .any((t) => t.type == 'STAR_STAR' || t.type == 'STAR_STAR_EQUALS')) {
    throw 'JavaScript exponentiation is unsupported in the bounded CST parser';
  }
  ASTNode node;
  try {
    node = asi.parseWithAsi(tokens, version);
  } on GrammarParseError catch (e) {
    throw 'JavaScript parse failed: $e';
  }
  checkBoundedSpines(node);
  return node;
}

/// The spine bound for [parseJavascriptCstBounded].
const int maxSpine = 512;

void checkBoundedSpines(ASTNode root) {
  try {
    checkChainSpine(root, maxSpine);
  } on ChainSpineError {
    throw 'JavaScript expression chain exceeds the bounded CST spine limit';
  }
}

/// A CST whose operator / member / call chains would fold into a
/// typed AST deeper than the caller's limit.
class ChainSpineError implements Exception {
  const ChainSpineError({required this.maxSpine, this.line, this.column});

  /// The limit the caller passed.
  final int maxSpine;

  /// 1-based line of the CST node at which the measure first crossed
  /// the limit — for a single long chain, the chain's first token.
  final int? line;

  /// 1-based column of that node.
  final int? column;

  @override
  String toString() {
    if (line != null && column != null) {
      return 'JavaScript expression chain at $line:$column is nested too deeply to compile (spine limit $maxSpine)';
    }
    return 'JavaScript expression chain is nested too deeply to compile (spine limit $maxSpine)';
  }
}

/// Bound the depth of the typed AST the bridge would build from
/// [root], without building it.
///
/// The grammar parses `a + b + … + z` as ONE flat CST node, so the
/// parser's rule-depth guard never sees it; the bridge folds it into
/// a left-nested typed AST. This measure predicts that depth
/// (`height = max child height + width + 1`, where chain rules
/// contribute operands − 1). Accepted iff every height ≤ [maxSpine].
/// The walk keeps its own explicit stack, so measuring a hostile
/// input cannot overflow either.
void checkChainSpine(ASTNode root, int maxSpine) {
  const flatChain = {
    'nullish_coalescing_expression',
    'logical_or_expression',
    'logical_and_expression',
    'bitwise_or_expression',
    'bitwise_xor_expression',
    'bitwise_and_expression',
    'equality_expression',
    'relational_expression',
    'shift_expression',
    'additive_expression',
    'multiplicative_expression',
    'exponentiation_expression',
    'call_expression',
    'optional_chain_expression',
    'member_expression',
    'new_expression',
  };
  // Each frame: (node, index of the next child to visit, max child
  // height so far).
  final pending = [(root, 0, 0)];
  while (pending.isNotEmpty) {
    final (node, nextChild, maxChildHeight) = pending.removeLast();
    if (nextChild < node.children.length) {
      pending.add((node, nextChild + 1, maxChildHeight));
      final child = node.children[nextChild];
      if (child is ASTNode) pending.add((child, 0, 0));
      continue;
    }
    final width = flatChain.contains(node.ruleName)
        ? (node.children.length - 1 < 0 ? 0 : node.children.length - 1)
        : 0;
    // Each child height has already been bounded. Avoid unchecked
    // addition for a public entry whose callers choose their own
    // source limits.
    if (width >= maxSpine || maxChildHeight >= maxSpine - width) {
      throw ChainSpineError(
          maxSpine: maxSpine, line: node.startLine, column: node.startColumn);
    }
    final height = maxChildHeight + width + 1;
    if (pending.isNotEmpty) {
      final parent = pending.removeLast();
      pending
          .add((parent.$1, parent.$2, parent.$3 > height ? parent.$3 : height));
    }
  }
}

/// Thrown when a string-version entry point gets a version outside
/// [supportedVersions]. Mirrors the reference's validation message.
class UnknownJavascriptVersion implements Exception {
  const UnknownJavascriptVersion(this.input);

  final String input;

  String get message {
    final valid = supportedVersions.map((v) => '"$v"').join(', ');
    return "Unknown JavaScript/ECMAScript version '$input'. Valid values: $valid";
  }

  @override
  String toString() => message;
}

String _validateVersion(String version) {
  if (!supportedVersions.contains(version)) {
    throw UnknownJavascriptVersion(version);
  }
  return version;
}

ParserGrammar _grammarFor(String version) =>
    // Validated by the caller (mirrors the reference's `.expect()`).
    grammar_data.parserGrammarFor(version)!;

/// Creates a [GrammarParser] for [source] with the [version] parser
/// grammar, with the recursion-depth guard opted in. Throws
/// [UnknownJavascriptVersion] for a version outside
/// [supportedVersions] and [LexerError] on unrecognized input.
GrammarParser createJavascriptParser(String source, String version) {
  _validateVersion(version);
  final tokens = tokenizeJavascript(source, version);
  return GrammarParser(tokens, _grammarFor(version),
      options: const GrammarParserOptions(maxDepth: asi.maxRuleDepth));
}

/// Parses [source] with the [version] grammar: no ASI, no
/// early-error check (unlike [parseJavascriptTyped]).
ASTNode parseJavascript(String source, String version) {
  try {
    return createJavascriptParser(source, version).parse();
  } on GrammarParseError catch (e) {
    throw 'JavaScript parse failed: $e';
  }
}

/// Typed version of [createJavascriptParser]. Takes an [EsVersion]
/// directly; cannot fail with an unknown-version error.
GrammarParser createJavascriptParserTyped(String source, EsVersion version) =>
    GrammarParser(
        tokenizeJavascriptTyped(source, version), _grammarFor(version.asStr()),
        options: const GrammarParserOptions(maxDepth: asi.maxRuleDepth));

/// Typed version of [parseJavascript]: Phase-1 ASI plus the
/// redeclaration early-error check. Takes an [EsVersion] directly.
ASTNode parseJavascriptTyped(String source, EsVersion version) {
  final tokens = tokenizeJavascriptTyped(source, version);
  ASTNode ast;
  try {
    ast = asi.parseWithAsi(tokens, version);
  } on GrammarParseError catch (e) {
    throw 'JavaScript parse failed: $e';
  }
  try {
    checkEarlyErrors(ast);
  } on EarlyError catch (e) {
    throw 'JavaScript parse failed: $e';
  }
  return ast;
}

/// CV-carrying twin of [parseJavascriptTyped]: routes through the
/// correlation-vector tokenizer so every token carries its own CV id,
/// then runs the identical Phase-1 ASI parse. Unlike
/// [parseJavascriptWithCv], this does *not* mint a program-root CV.
ASTNode parseJavascriptTypedWithCv(
    String source, String sourceFile, EsVersion version, CVLog cv) {
  final cvTokens = tokenizeJavascriptWithCv(source, sourceFile, version, cv);
  final tokens = [
    for (final t in cvTokens)
      Token(
          type: t.token.type,
          value: t.token.value,
          line: t.token.line,
          column: t.token.column,
          flags: t.token.flags,
          cv: t.cv)
  ];
  ASTNode ast;
  try {
    ast = asi.parseWithAsi(tokens, version);
  } on GrammarParseError catch (e) {
    throw 'JavaScript parse failed: $e';
  }
  try {
    checkEarlyErrors(ast);
  } on EarlyError catch (e) {
    throw 'JavaScript parse failed: $e';
  }
  return ast;
}

/// A parsed program paired with the correlation-vector ID assigned
/// to its root by [parseJavascriptWithCv].
final class ProgramWithCv {
  const ProgramWithCv({required this.ast, required this.cv});

  /// The parsed AST. v1 still uses the generic [ASTNode].
  final ASTNode ast;

  /// The CV ID assigned to the program root.
  final String cv;
}

/// Parse JavaScript source and plumb correlation vectors (v1:
/// root-only): tokenize with CV plumbing, parse, mint the
/// program-root CV by merging every token's CV, and append a
/// `parser`/`constructed` contribution.
ProgramWithCv parseJavascriptWithCv(
    String source, String sourceFile, EsVersion version, CVLog cv) {
  // 1. Tokenize with CV plumbing.
  final cvTokens = tokenizeJavascriptWithCv(source, sourceFile, version, cv);
  final tokenCvIds = [for (final t in cvTokens) t.cv];
  // Stamp each token's CvId onto the token itself so it rides
  // through the parser to the bridge unchanged.
  final tokens = [
    for (final t in cvTokens)
      Token(
          type: t.token.type,
          value: t.token.value,
          line: t.token.line,
          column: t.token.column,
          flags: t.token.flags,
          cv: t.cv)
  ];

  // 2. Parse via the existing GrammarParser with the depth guard.
  ASTNode ast;
  try {
    ast = GrammarParser(tokens, _grammarFor(version.asStr()),
            options: const GrammarParserOptions(maxDepth: asi.maxRuleDepth))
        .parse();
  } on GrammarParseError catch (e) {
    throw 'JavaScript parse failed: $e';
  }

  // 3. Mint the program-root CV by merging every token's CV.
  late final String programCv;
  try {
    programCv =
        cv.tryMerge(tokenCvIds, Origin(source: sourceFile, location: '0:0'));
  } on CvError catch (e) {
    throw 'JavaScript parser CV construction failed: $e';
  }

  // 4. Append the "constructed" contribution.
  try {
    cv.contribute(programCv, 'parser', 'constructed', {
      'rule': ast.ruleName,
      'version': version.asStr(),
    });
  } on CvError catch (e) {
    throw 'JavaScript parser CV contribution failed: $e';
  }

  return ProgramWithCv(ast: ast, cv: programCv);
}
