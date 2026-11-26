/// Haskell tokenization over the compiled versioned grammars:
/// version resolution and the one-shot entry point. Token types keep
/// their grammar names verbatim; the final token is always `EOF`.
library;

import 'package:coding_adventures_lexer/lexer.dart';

import '_grammar.dart';

export '_grammar.dart' show supportedHaskellVersions, tokenGrammarForVersion;

/// The default Haskell version, mirroring the reference's
/// `DEFAULT_VERSION`. Exported for downstream crates; the entry
/// point below resolves versions strictly and does not apply it.
const String defaultHaskellVersion = '2010';

/// Resolves [version] to a supported version, throwing an
/// [ArgumentError] carrying the reference's exact message for
/// anything else (the reference returns `Err(String)` there
/// instead).
String resolveHaskellVersion(String version) {
  if (supportedHaskellVersions.contains(version)) {
    return version;
  }
  final valid = supportedHaskellVersions.map((v) => '"$v"').join(', ');
  throw ArgumentError(
    "Unknown Haskell version '$version'. Valid values: $valid",
  );
}

/// Tokenizes Haskell [source] under the [version] grammar.
///
/// There is no `createHaskellLexer` factory: every Haskell grammar
/// runs in layout mode, which only the [grammarTokenize] one-shot
/// serves ([GrammarLexer] is standard-mode only).
/// Throws [ArgumentError] for an unknown version and [LexerError] on
/// unrecognized input (the reference wraps the latter in a
/// `'Haskell tokenization failed: …'` string; Dart lanes propagate
/// the structured error instead).
List<Token> tokenizeHaskell(String source, String version) => grammarTokenize(
    source, tokenGrammarForVersion(resolveHaskellVersion(version)));
