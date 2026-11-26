# coding_adventures_haskell_lexer (Dart)

Haskell lexer backed by compiled versioned token grammars. The
Dart lane of the Rust `haskell-lexer` crate — one token definition
per version (`code/grammars/haskell/haskell*.tokens`) powers every
implementation.

```dart
import 'package:coding_adventures_haskell_lexer/haskell_lexer.dart';

final tokens = tokenizeHaskell('let\n  x = y\nin x', '2010');
print(tokens.first.value); // let
```

## API

- `tokenizeHaskell(source, version)` tokenizes under exactly one
  version (`'1.0'` … `'2010'`); unknown versions throw
  `ArgumentError` carrying the reference's exact message.
- `createHaskellLexer` is absent (see divergences):
  `tokenizeHaskell` is the only entry point.
- `supportedHaskellVersions`, `defaultHaskellVersion` (`'2010'`),
  `resolveHaskellVersion`, and `tokenGrammarForVersion` mirror the
  reference constants and helpers.

## Deliberate divergences from the reference

- There is no `createHaskellLexer` factory: every Haskell grammar
  runs in layout mode, which only the `grammarTokenize` one-shot
  serves (`GrammarLexer` is standard-mode only) — the same split
  the python lane uses.
- Failures throw instead of returning `Result<_, String>`:
  unknown versions throw `ArgumentError` (same message text), lex
  failures propagate the engine's structured `LexerError`
  (positions included).
