/// XML parsing over the compiled grammar: the factory, the
/// throwing source one-shot, and its nullable twin.
///
/// The pipeline: the XML lexer tokenizes, the shared [GrammarParser]
/// builds a generic tree from `xml.grammar`, and the builder lowers
/// it onto the typed, namespace-resolved [XmlDocument] — matching
/// end-tag names, binding prefixes, and decoding entities.
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_xml_lexer/xml_lexer.dart';

import '_grammar.dart';
import 'ast.dart';
import 'builder.dart';

/// Recursion-depth cap for the XML [GrammarParser].
///
/// Mirrors the reference's use of the shared default (128): XML
/// nests without bound (`element → content → element`), so the cap
/// turns over-deep input into a normal error well below the overflow
/// point. (The Dart engine exposes no named default, so the value is
/// spelled out.)
const int maxRuleDepth = 128;

/// Create a [GrammarParser] configured for XML.
///
/// This tokenizes the source with the XML lexer and pairs the tokens
/// with the compiled `xml.grammar`. Most callers want [parseXml]
/// instead, which also builds the typed [XmlDocument]; this factory
/// is exposed for callers that want the raw generic tree.
/// Throws [LexerError] when [source] does not lex (the reference
/// factory panics there too).
GrammarParser createXmlParser(String source) {
  final tokens = tokenizeXml(source);
  return GrammarParser(
    tokens,
    parserGrammar,
    options: const GrammarParserOptions(maxDepth: maxRuleDepth),
  );
}

/// Parse XML source text into a namespace-aware [XmlDocument].
///
/// Throws [XmlParseError] if the input is not well-formed, if a
/// namespace prefix is unbound, or if an entity reference is
/// malformed. Lexer-level problems surface as [XmlParseError] with
/// positions rather than panicking (this is why [parseXml] does not
/// reuse [createXmlParser], which follows the panicking glue).
XmlDocument parseXml(String source) {
  final List<Token> tokens;
  try {
    tokens = createXmlLexer(source).tokenize();
  } on LexerError catch (e) {
    throw XmlParseError(message: e.message, line: e.line, column: e.column);
  }
  final ASTNode root;
  try {
    root = GrammarParser(tokens, parserGrammar,
            options: const GrammarParserOptions(maxDepth: maxRuleDepth))
        .parse();
  } on GrammarParseError catch (e) {
    final token = e.token;
    throw XmlParseError(
        message: e.message, line: token?.line, column: token?.column);
  }
  return buildDocument(root);
}

/// Parse XML source text, returning `null` instead of throwing.
/// Mirrors [parseXml] with idiomatic Dart nullability (catch
/// [XmlParseError] for the reason). The reference exposes no
/// `Result`-shaped twin beyond [parseXml] itself; this twin exists
/// for lane API consistency.
XmlDocument? tryParseXml(String source) {
  try {
    return parseXml(source);
  } on XmlParseError {
    return null;
  }
}
