import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_javascript_lexer/coding_adventures_javascript_lexer.dart'
    show tokenizeJavascript;
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';

import '_grammar.dart' as g_generic;
import '_grammar_es1.dart' as g_es1;
import '_grammar_es3.dart' as g_es3;
import '_grammar_es5.dart' as g_es5;
import '_grammar_es2015.dart' as g_es2015;
import '_grammar_es2016.dart' as g_es2016;
import '_grammar_es2017.dart' as g_es2017;
import '_grammar_es2018.dart' as g_es2018;
import '_grammar_es2019.dart' as g_es2019;
import '_grammar_es2020.dart' as g_es2020;
import '_grammar_es2021.dart' as g_es2021;
import '_grammar_es2022.dart' as g_es2022;
import '_grammar_es2023.dart' as g_es2023;
import '_grammar_es2024.dart' as g_es2024;
import '_grammar_es2025.dart' as g_es2025;
import 'constants.dart';
import 'errors.dart';

/// Resolves and validates a JavaScript edition version string for parsing.
///
/// Returns canonical version string. Throws
/// [InvalidJavascriptParserVersionException] if unsupported.
String resolveJavascriptParserVersion([String? version]) {
  final normalized = (version ?? '').trim().toLowerCase();
  final resolved = javascriptParserVersionAliases[normalized];
  if (resolved == null) {
    throw const InvalidJavascriptParserVersionException();
  }
  return resolved;
}

/// Returns the embedded pre-compiled [ParserGrammar] for [version].
ParserGrammar loadJavascriptParserGrammar({String? version}) {
  final resolved = resolveJavascriptParserVersion(version);
  return switch (resolved) {
    'javascript' => g_generic.parserGrammar,
    'es1' => g_es1.parserGrammar,
    'es3' => g_es3.parserGrammar,
    'es5' => g_es5.parserGrammar,
    'es2015' => g_es2015.parserGrammar,
    'es2016' => g_es2016.parserGrammar,
    'es2017' => g_es2017.parserGrammar,
    'es2018' => g_es2018.parserGrammar,
    'es2019' => g_es2019.parserGrammar,
    'es2020' => g_es2020.parserGrammar,
    'es2021' => g_es2021.parserGrammar,
    'es2022' => g_es2022.parserGrammar,
    'es2023' => g_es2023.parserGrammar,
    'es2024' => g_es2024.parserGrammar,
    'es2025' => g_es2025.parserGrammar,
    _ => throw const InvalidJavascriptParserVersionException(),
  };
}

bool _isPrefixOperator(Token token) {
  return switch (token.type) {
    tokenTypeBang ||
    tokenTypeTilde ||
    tokenTypePlus ||
    tokenTypeMinus ||
    tokenTypePlusPlus ||
    tokenTypeMinusMinus =>
      true,
    _ => prefixOperatorKeywords.contains(token.value),
  };
}

/// Validates that token count and combined nesting depth remain within bounds.
///
/// Parentheses, braces, brackets, and consecutive prefix operators share one
/// combined depth counter so mixed nesting cannot multiply the effective
/// recursion ceiling.
void _validateTokens(List<Token> tokens) {
  if (tokens.length > maxTokenCount) {
    throw const JavascriptParseException.tokenCountExceeded();
  }

  var depth = 0;
  var consecutivePrefixOps = 0;

  for (final token in tokens) {
    switch (token.type) {
      case tokenTypeLParen || tokenTypeLBrace || tokenTypeLBracket:
        consecutivePrefixOps = 0;
        depth++;
        if (depth > maxNestingDepth) {
          throw const JavascriptParseException.nestingTooDeep();
        }
      case tokenTypeRParen || tokenTypeRBrace || tokenTypeRBracket:
        consecutivePrefixOps = 0;
        if (depth > 0) {
          depth--;
        }
      default:
        if (_isPrefixOperator(token)) {
          consecutivePrefixOps++;
          if (depth + consecutivePrefixOps > maxNestingDepth) {
            throw const JavascriptParseException.nestingTooDeep();
          }
        } else {
          consecutivePrefixOps = 0;
        }
    }
  }
}

List<Token> _prepareTokens(List<Token> tokens) {
  _validateTokens(tokens);
  return List<Token>.unmodifiable(tokens);
}

/// A grammar-driven syntax analyzer for JavaScript and ECMAScript editions.
class JavascriptParser {
  /// Constructs a JavaScript parser by tokenizing [source].
  JavascriptParser(
    String source, {
    String? version,
    this.options,
  })  : version = resolveJavascriptParserVersion(version),
        tokens = _prepareTokens(
          tokenizeJavascript(source, version: version),
        );

  /// Constructs a JavaScript parser directly from a pre-tokenized token stream.
  JavascriptParser.fromTokens(
    List<Token> tokens, {
    String? version,
    this.options,
  })  : version = resolveJavascriptParserVersion(version),
        tokens = _prepareTokens(tokens);

  /// Canonical JavaScript edition version string.
  final String version;

  /// The immutable tokens to be parsed.
  final List<Token> tokens;

  /// Optional parser configuration options.
  final GrammarParserOptions? options;

  /// Parses the token stream into a generic [ASTNode] parse tree.
  ///
  /// Throws [JavascriptParseException] on syntax errors or recursion limits.
  ASTNode parse() {
    final grammar = loadJavascriptParserGrammar(version: version);
    final parser = GrammarParser(tokens, grammar, options: options);
    try {
      return parser.parse();
    } on GrammarDepthExceededError {
      throw const JavascriptParseException.nestingTooDeep();
    } on GrammarParseError catch (e) {
      throw JavascriptParseException.syntaxError(
        line: e.token?.line,
        column: e.token?.column,
      );
    } on StackOverflowError {
      throw const JavascriptParseException.nestingTooDeep();
    }
  }
}

/// Creates a configured [JavascriptParser] for [source] text.
JavascriptParser createJavascriptParser(
  String source, {
  String? version,
  GrammarParserOptions? options,
}) =>
    JavascriptParser(source, version: version, options: options);

/// Alias for [createJavascriptParser] with PascalCase casing.
JavascriptParser createJavaScriptParser(
  String source, {
  String? version,
  GrammarParserOptions? options,
}) =>
    createJavascriptParser(source, version: version, options: options);

/// Parses JavaScript [source] text and returns an [ASTNode] tree.
ASTNode parseJavascript(
  String source, {
  String? version,
  GrammarParserOptions? options,
}) =>
    createJavascriptParser(source, version: version, options: options).parse();

/// Alias for [parseJavascript] with PascalCase casing.
ASTNode parseJavaScript(
  String source, {
  String? version,
  GrammarParserOptions? options,
}) =>
    parseJavascript(source, version: version, options: options);

/// Parses pre-tokenized [tokens] and returns an [ASTNode] tree.
ASTNode parseJavascriptTokens(
  List<Token> tokens, {
  String? version,
  GrammarParserOptions? options,
}) =>
    JavascriptParser.fromTokens(tokens, version: version, options: options)
        .parse();

/// Alias for [parseJavascriptTokens] with PascalCase casing.
ASTNode parseJavaScriptTokens(
  List<Token> tokens, {
  String? version,
  GrammarParserOptions? options,
}) =>
    parseJavascriptTokens(tokens, version: version, options: options);
