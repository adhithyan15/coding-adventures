# coding_adventures_dot_lexer (Dart)

Lexer for the DOT graph description language. The Dart lane of the
Rust `dot-lexer` crate — a hand-written byte scanner, not a
compiled grammar.

```dart
import 'package:coding_adventures_dot_lexer/dot_lexer.dart';

final result = tokenise('digraph G { A -> B }');
print(result.tokens[0].kind); // DotTokenKind.digraph
```

## API

- `tokenise(source)` returns a [DotLexResult] with all `tokens`
  (including the final `eof` sentinel) plus any non-fatal `errors`.
  Errors never abort the scan: the offending character is skipped
  and lexing continues.
- [DotToken] carries `kind`, `value`, and 1-based `line`/`col`.
  Keywords and punctuation have an empty `value`; `id` carries the
  resolved text.
- [DotTokenKind] covers the six keywords (matched
  case-insensitively), eight punctuation marks, the two edge
  operators, `id`, and `eof`.
- `dotLexerVersion` mirrors the reference `VERSION`.

## Deliberate divergences from the reference

- None in behavior: the scanner walks the UTF-8 bytes exactly as
  the reference does (columns count bytes; non-ASCII bytes land in
  identifier values one Latin-1 character per byte), keyword
  matching lowercases ASCII only, and every error message is
  byte-identical.
- Naming follows Dart conventions (`tokenise` keeps the
  reference's British spelling; `Token`/`TokenKind`/`LexError`/
  `LexResult` gain a `Dot` prefix to avoid clashes with the shared
  lexer engine's types).
