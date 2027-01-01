import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_lexer/lexer.dart';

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

/// Resolves and validates a JavaScript or ECMAScript edition version string.
///
/// Returns canonical version string. Throws [InvalidJavascriptVersionException]
/// if unsupported.
String resolveJavascriptVersion([String? version]) {
  final normalized = (version ?? '').trim().toLowerCase();
  final resolved = javascriptVersionAliases[normalized];
  if (resolved == null) {
    throw const InvalidJavascriptVersionException();
  }
  return resolved;
}

/// Returns the embedded pre-compiled [TokenGrammar] for [version].
TokenGrammar loadJavascriptTokenGrammar({String? version}) {
  final resolved = resolveJavascriptVersion(version);
  return switch (resolved) {
    'javascript' => g_generic.tokenGrammar,
    'es1' => g_es1.tokenGrammar,
    'es3' => g_es3.tokenGrammar,
    'es5' => g_es5.tokenGrammar,
    'es2015' => g_es2015.tokenGrammar,
    'es2016' => g_es2016.tokenGrammar,
    'es2017' => g_es2017.tokenGrammar,
    'es2018' => g_es2018.tokenGrammar,
    'es2019' => g_es2019.tokenGrammar,
    'es2020' => g_es2020.tokenGrammar,
    'es2021' => g_es2021.tokenGrammar,
    'es2022' => g_es2022.tokenGrammar,
    'es2023' => g_es2023.tokenGrammar,
    'es2024' => g_es2024.tokenGrammar,
    'es2025' => g_es2025.tokenGrammar,
    _ => throw const InvalidJavascriptVersionException(),
  };
}

void _validateSource(String source) {
  if (source.length > maxSourceLength) {
    throw const InvalidJavascriptSourceException.sourceTooLarge();
  }

  for (final scalar in source.runes) {
    if (scalar < minUnicodeScalar ||
        scalar > maxUnicodeScalar ||
        (scalar >= highSurrogateMin && scalar <= lowSurrogateMax)) {
      throw const InvalidJavascriptSourceException.invalidSurrogates();
    }
  }
}

/// A grammar-driven lexical analyzer for JavaScript and ECMAScript editions.
final class JavascriptLexer {
  /// Constructs a [JavascriptLexer] for [source] text.
  ///
  /// Source bounds and UTF-16 encoding are validated BEFORE version resolution.
  JavascriptLexer(this.source, {String? version})
      : version = _initLexer(source, version);

  static String _initLexer(String source, String? version) {
    _validateSource(source);
    return resolveJavascriptVersion(version);
  }

  /// The input JavaScript source code.
  final String source;

  /// The canonical resolved JavaScript edition version string.
  final String version;

  /// Tokenizes the source text and returns the complete token stream.
  List<Token> tokenize() => tokenizeJavascript(source, version: version);
}

/// Creates a [JavascriptLexer] instance for [source].
JavascriptLexer createJavascriptLexer(String source, {String? version}) =>
    JavascriptLexer(source, version: version);

/// Alias for [createJavascriptLexer] with PascalCase casing.
JavascriptLexer createJavaScriptLexer(String source, {String? version}) =>
    createJavascriptLexer(source, version: version);

/// Tokenizes [source] using the JavaScript grammar for [version].
List<Token> tokenizeJavascript(String source, {String? version}) {
  _validateSource(source);
  final resolved = resolveJavascriptVersion(version);
  final grammar = loadJavascriptTokenGrammar(version: resolved);

  try {
    return List<Token>.unmodifiable(GrammarLexer(source, grammar).tokenize());
  } on LexerError catch (e) {
    throw JavascriptLexicalException(line: e.line, column: e.column);
  }
}

/// Alias for [tokenizeJavascript] with PascalCase casing.
List<Token> tokenizeJavaScript(String source, {String? version}) =>
    tokenizeJavascript(source, version: version);

/// Alias for [tokenizeJavascript] matching TypeScript/Python naming.
List<Token> tokenizeJavascriptLexer(String source, {String? version}) =>
    tokenizeJavascript(source, version: version);
