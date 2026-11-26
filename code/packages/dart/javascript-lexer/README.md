# coding_adventures_javascript_lexer (Dart)

JavaScript lexer backed by compiled ECMAScript token grammars. The
Dart lane of the Rust `javascript-lexer` crate — one token
definition per edition (`code/grammars/ecmascript/es*.tokens`, plus
the generic `code/grammars/javascript/javascript.tokens`) powers
every implementation.

```dart
import 'package:coding_adventures_javascript_lexer/javascript_lexer.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';

final tokens = tokenizeJavascriptTyped('let x = 1;', EsVersion.es2025);
print(tokens.map((t) => t.value).join(' '));
// let x = 1 ;
```

## API

- `tokenizeJavascript(source, version)` / `createJavascriptLexer`
  take a version string (`''` for the generic subset grammar, or
  `'es1'` … `'es2025'`); unknown versions throw
  `UnknownJavascriptVersion`.
- `tokenizeJavascriptTyped(source, version)` /
  `createJavascriptLexerTyped(source, version)` take an `EsVersion`
  directly and cannot fail version validation.
- `tokenizeJavascriptWithCv(source, sourceFile, version, cv)`
  pairs every token with a fresh correlation-vector ID in `cv`.
- Lex failures throw the engine's structured `LexerError`; CV
  allocation failures throw the log's `CvError`.
- `supportedVersions`, `defaultVersion` (`'es2025'`), and
  `defaultEsVersion` mirror the reference constants.

## Deliberate divergences from the reference

- Failures throw instead of returning `Result<_, String>`:
  unknown versions throw `UnknownJavascriptVersion` (same message
  text), lex failures propagate the engine's `LexerError`
  (positions included), CV failures propagate `CvError`. The
  reference's `"JavaScript tokenization failed: …"` and
  `"JavaScript lexer CV creation failed: …"` string wrappers are
  not reproduced — the structured errors carry strictly more.
- `tokenize_javascript_typed_with_ranges` is not ported: it needs
  the engine's lexical-snapshot subsystem (`LexicalSnapshot`,
  partition validation), which the Dart lexer does not implement.
  Likewise the `lexical_ranges.rs` snapshot assertions and the
  `html_close_linear.rs` allocator-counting test (Dart has no
  allocator hooks; object references make that quadratic-copy path
  impossible by construction). The portable kernels (typed
  tokenization of astral/LS/PS inputs, bare-terminator splitting)
  are covered here.
- The Annex B `HTML_CLOSE_COMMENT_REST` pattern is spelled with
  4-hex escapes (`[^\n\r\u2028\u2029]`, matching the `.tokens`
  files' own spelling) instead of the reference's
  `[^\n\r\u{2028}\u{2029}]`: Dart RegExp does not understand
  `\u{…}`. Same character class, verified by test.
- This lane required a shared-engine fix, committed separately on
  this branch: `fix(dart-lexer): port gap-044b
  template-context tracking`. It activates only for grammars
  emitting `TEMPLATE_*` tokens; the engine suite stays 131/131
  green.
