/// JavaScript tokenization over compiled ECMAScript token grammars
/// (es1 through es2025): version validation, lexer factories,
/// one-shot entry points, the Annex B HTML-close-comment callback,
/// and correlation-vector plumbing.
///
/// Token types keep their grammar names verbatim; the final token is
/// always `EOF`.
library;

import 'package:coding_adventures_correlation_vector/correlation_vector.dart';
import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_lexer/lexer.dart';

import '_grammar.dart' as grammar_data;

/// Every version string [`tokenizeJavascript`] accepts: the empty
/// string (the legacy generic grammar) plus one per edition.
const List<String> supportedVersions = [
  '',
  'es1',
  'es3',
  'es5',
  'es2015',
  'es2016',
  'es2017',
  'es2018',
  'es2019',
  'es2020',
  'es2021',
  'es2022',
  'es2023',
  'es2024',
  'es2025',
];

/// The default version. New code should prefer [defaultEsVersion].
const String defaultVersion = 'es2025';

/// Typed default version. New code should prefer this over
/// [defaultVersion].
const EsVersion defaultEsVersion = EsVersion.es2025;

/// Thrown when a string-version entry point gets a version outside
/// [supportedVersions]. Mirrors the reference's validation message.
class UnknownJavascriptVersion implements Exception {
  const UnknownJavascriptVersion(this.input);

  final String input;

  String get message {
    final valid = supportedVersions.map((v) => '"$v"').join(', ');
    return "Unknown JavaScript/ECMAScript version '$input'. "
        'Valid values: $valid';
  }

  @override
  String toString() => message;
}

/// The compiled token grammar for [version]; throws
/// [UnknownJavascriptVersion] for anything outside
/// [supportedVersions].
///
/// Public-in-src (the reference keeps the lookup private but tests it
/// in-crate); the barrel exposes only the entry points.
TokenGrammar tokenGrammarForVersion(String version) {
  switch (version) {
    case '':
      return grammar_data.tokenGrammarGeneric;
    case 'es1':
      return grammar_data.tokenGrammarEs1;
    case 'es3':
      return grammar_data.tokenGrammarEs3;
    case 'es5':
      return grammar_data.tokenGrammarEs5;
    case 'es2015':
      return grammar_data.tokenGrammarEs2015;
    case 'es2016':
      return grammar_data.tokenGrammarEs2016;
    case 'es2017':
      return grammar_data.tokenGrammarEs2017;
    case 'es2018':
      return grammar_data.tokenGrammarEs2018;
    case 'es2019':
      return grammar_data.tokenGrammarEs2019;
    case 'es2020':
      return grammar_data.tokenGrammarEs2020;
    case 'es2021':
      return grammar_data.tokenGrammarEs2021;
    case 'es2022':
      return grammar_data.tokenGrammarEs2022;
    case 'es2023':
      return grammar_data.tokenGrammarEs2023;
    case 'es2024':
      return grammar_data.tokenGrammarEs2024;
    case 'es2025':
      return grammar_data.tokenGrammarEs2025;
    default:
      throw UnknownJavascriptVersion(version);
  }
}

// ---------------------------------------------------------------------------
// Annex B: SingleLineHTMLCloseComment (`-->` at the start of a line)
// ---------------------------------------------------------------------------
//
// Browsers have always let a script hide itself from pre-`<script>`
// browsers inside an HTML comment, and ECMA-262 Annex B §B.1.1
// ("HTML-like Comments") keeps that working. One of its forms is the
// *close* comment: a `-->` that starts a line (only whitespace and
// `/* ... */` comments may come before it on that line) runs to the
// end of the line and is ignored, exactly like `//`.
//
// The token grammars cannot say "at the start of a line" (a skip
// pattern is a regex anchored at the current position, with no
// look-behind), so the grammar alone lexes that `-->` as `--` then
// `>`. The lexer does know which tokens a line terminator preceded:
// it sets TOKEN_PRECEDED_BY_NEWLINE from the trivia it skipped, and
// that trivia includes any `/* ... */` comments. So an on-token
// callback recognises the comment where the grammar can't:
//
// ```text
//   MINUS_MINUS, line-leading, next char `>`   →  drop it, push the
//                                                 `html_close_comment` group
//   HTML_CLOSE_COMMENT_REST (`>` ... end of line) →  drop it, pop the group
// ```
//
// The group holds that single pattern and is exclusive. Both tokens
// are suppressed, so no F10 mode transition fires on them and the
// regex-vs-division mode on the far side of the comment is the one
// before it. The line terminator that ends the comment is ordinary
// skipped trivia, so the next token is still flagged as
// newline-preceded, which is what ASI needs.
//
// "Line-leading" also covers the very start of the input. ES2024
// test262 accepts `-->` as the first thing in a Script.
//
// This applies to every edition and to module code too, which Annex B
// does not ask for. It is safe because, read as code, a line-leading
// `-->` can never be part of a valid program: a postfix `--` may not
// follow a line terminator, so the `--` would have to be a prefix
// operator, and `>` cannot start its operand.
//
// The *open* comment `<!--` is not handled. Unlike `-->`, it changes
// the meaning of valid module code (`a<!--b` is `a < !(--b)` there),
// so it needs a script-vs-module goal that the lexer does not have.

/// The pattern group pushed after a line-leading `--` whose next char
/// is `>`.
const String htmlCloseCommentGroup = 'html_close_comment';

/// The rest of an HTML close comment: the `>` of `-->`, then
/// everything up to (not including) the next LineTerminator (LF, CR,
/// LS or PS).
const String htmlCloseCommentRest = 'HTML_CLOSE_COMMENT_REST';

/// Build the GrammarLexer every entry point in this library uses.
///
/// Sources that do not contain `-->` at all (almost all of them) get
/// the plain grammar lexer with no callback, so they pay nothing for
/// Annex B. The others get the `html_close_comment` group and
/// [skipHtmlCloseComment].
///
/// The reference mutates the grammar's group map in place; Dart
/// grammars freeze it, so this copies the grammar with the group
/// added. Public-in-src for white-box tests; not barreled.
GrammarLexer javascriptLexer(String source, TokenGrammar grammar) {
  if (!source.contains('-->')) {
    return GrammarLexer(source, grammar);
  }
  final withGroup = TokenGrammar(
    version: grammar.version,
    caseInsensitive: grammar.caseInsensitive,
    definitions: grammar.definitions,
    keywords: grammar.keywords,
    mode: grammar.mode,
    skipDefinitions: grammar.skipDefinitions,
    reservedKeywords: grammar.reservedKeywords,
    escapeMode: grammar.escapeMode,
    errorDefinitions: grammar.errorDefinitions,
    groups: {
      ...grammar.groups,
      htmlCloseCommentGroup: const PatternGroup(
        name: htmlCloseCommentGroup,
        definitions: [
          TokenDefinition(
            name: htmlCloseCommentRest,
            // Same class as the reference's
            // `">[^\n\r\u{2028}\u{2029}]*"`, spelled with 4-hex
            // escapes: Dart RegExp does not understand `\u{...}`.
            pattern: r">[^\n\r\u2028\u2029]*",
            isRegex: true,
            lineNumber: 0,
          ),
        ],
      ),
    },
    caseSensitive: grammar.caseSensitive,
    layoutKeywords: grammar.layoutKeywords,
    contextKeywords: grammar.contextKeywords,
    softKeywords: grammar.softKeywords,
    startMode: grammar.startMode,
    transitions: grammar.transitions,
  );
  final lexer = GrammarLexer(source, withGroup);
  lexer.setOnToken(skipHtmlCloseComment);
  return lexer;
}

/// The on-token callback that turns a line-leading `-->` into a
/// comment. Public-in-src for white-box tests; not barreled.
void skipHtmlCloseComment(Token token, LexerContext ctx) {
  switch (token.type) {
    case 'MINUS_MINUS' when startsLine(token, ctx) && ctx.peek(1) == '>':
      ctx.suppress();
      // The group is registered by [javascriptLexer] above.
      ctx.pushGroup(htmlCloseCommentGroup);
    case htmlCloseCommentRest:
      ctx.suppress();
      ctx.popGroup();
    default:
      break;
  }
}

/// Whether [token] is the first token on its line: a line terminator
/// was skipped since the previous token, or nothing has been emitted
/// yet. Public-in-src for white-box tests; not barreled.
bool startsLine(Token token, LexerContext ctx) =>
    ((token.flags ?? 0) & TOKEN_PRECEDED_BY_NEWLINE) != 0 ||
    ctx.previousToken == null;

/// Creates a [GrammarLexer] for [source] with the [version] token
/// grammar. Throws [UnknownJavascriptVersion] for a version outside
/// [supportedVersions].
GrammarLexer createJavascriptLexer(String source, String version) =>
    javascriptLexer(source, tokenGrammarForVersion(version));

/// Tokenizes [source] in one shot with the [version] token grammar.
///
/// Throws [UnknownJavascriptVersion] for a version outside
/// [supportedVersions], and the engine's [LexerError] on
/// unrecognized input. The reference wraps lex failures in a
/// `"JavaScript tokenization failed: ..."` string; this lane lets the
/// structured error propagate (it carries positions the string
/// cannot).
List<Token> tokenizeJavascript(String source, String version) =>
    createJavascriptLexer(source, version).tokenize();

/// Typed version of [createJavascriptLexer]. Takes an [EsVersion]
/// directly; cannot fail with an unknown-version error.
GrammarLexer createJavascriptLexerTyped(String source, EsVersion version) =>
    javascriptLexer(source, tokenGrammarForVersion(version.asStr()));

/// Typed version of [tokenizeJavascript]. Takes an [EsVersion]
/// directly; cannot fail with an unknown-version error. The only
/// error path is tokenization itself ([LexerError]).
List<Token> tokenizeJavascriptTyped(String source, EsVersion version) =>
    createJavascriptLexerTyped(source, version).tokenize();

/// A token paired with the correlation-vector ID assigned to it by
/// [tokenizeJavascriptWithCv].
///
/// The CV ID is a string in the same format that [CVLog] returns.
/// Downstream consumers (the parser, the AST) can look it up in the
/// same `CVLog` they passed in.
final class TokenWithCv {
  const TokenWithCv({required this.token, required this.cv});

  /// The token as produced by [tokenizeJavascriptTyped]. Fields are
  /// unchanged; nothing about the token itself depends on CV
  /// plumbing.
  final Token token;

  /// The CV ID assigned to this token.
  final String cv;

  @override
  bool operator ==(Object other) =>
      other is TokenWithCv && other.token == token && other.cv == cv;

  @override
  int get hashCode => Object.hash(token, cv);

  @override
  String toString() => 'TokenWithCv($token, $cv)';
}

/// Tokenize and assign a fresh correlation-vector ID to every emitted
/// token.
///
/// Per CLOC03 §"Stage 1 — Lexer", every token gets exactly one
/// `CVLog` create call with an [Origin] whose `source` is
/// [sourceFile] and whose `location` is `"line:col"` built from the
/// token's own `line` and `column` fields. No `Contribution` is
/// appended; lexing is creation, not modification.
///
/// [sourceFile] should be the path or display name of the input file
/// (e.g. `"src/api.js"`). For stdin input the repo convention is
/// `"stdin"`.
///
/// Allocation failures throw the [CvError] the log reports (the
/// reference wraps it in a `"JavaScript lexer CV creation failed:
/// ..."` string; the structured error propagates here instead).
List<TokenWithCv> tokenizeJavascriptWithCv(
  String source,
  String sourceFile,
  EsVersion version,
  CVLog cv,
) {
  final tokens = tokenizeJavascriptTyped(source, version);
  final out = <TokenWithCv>[];
  for (final token in tokens) {
    final origin = Origin(
      source: sourceFile,
      location: '${token.line}:${token.column}',
    );
    final id = cv.tryCreate(origin);
    out.add(TokenWithCv(token: token, cv: id));
  }
  return out;
}
