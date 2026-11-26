# coding_adventures_wolfram_parser (Dart)

Wolfram parser driven by the compiled `wolfram.grammar` grammar. The
Dart lane of the Rust `wolfram-parser` crate — one language
definition (`code/grammars/wolfram/wolfram.grammar`) powers every
implementation.

```dart
import 'package:coding_adventures_wolfram_parser/wolfram_parser.dart';

final ast = parseWolfram('Sin[x] + 1\n');
print(ast.ruleName);
// program
```

## API

- `parseWolfram(source)` parses into an `ASTNode` rooted at
  `program`.
- `tryParseWolfram(source)` is the nullable twin: `null` instead of
  throwing, with idiomatic Dart nullability. Like the reference's
  `Result`-returning `try_parse_wolfram`, it is fully fallible —
  lexical errors become `null` too.
- `createWolframParser(source)` returns the underlying
  `GrammarParser` with the Wolfram grammar and the recursion-depth
  guard (`maxRuleDepth` 1300) enabled.
- Lex failures throw the engine's `LexerError`; syntax failures and
  depth-cap trips throw `GrammarParseError`.

## Deliberate divergences from the reference

- Errors propagate as the structured engine errors instead of
  panicking or a `Result<String>`, and the nullable twin returns
  null instead of `Err(String)`: Dart lanes throw or return null
  (the lexer/parser precedent) rather than stringifying errors.
- The depth cap is 1300, not the reference's 2000 — measured fresh
  on this platform instead of copied. The reference calibrates for
  a 512 MiB-stack deployment; on the Dart VM, 98 levels (≈1960 rule
  frames) overflow the isolate stack with an uncaught `Stack
  Overflow` (probe-verified: exit 255). Subprocess-per-point binary
  search puts the Dart crash floor at ~1860 rule frames, so 1300
  (~30% below, the family margin) trips cleanly first — the
  reference's own sanctioned fallback. Real-nesting headroom (63
  parse, 64 trip) is re-measured on this engine and pinned by test,
  and still covers the reference consumer's tested 40-level case
  with margin.
