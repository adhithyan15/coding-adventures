# coding_adventures_twig_parser (Dart)

Twig parser driven by the compiled `twig.grammar` grammar. The
Dart lane of the Rust `twig-parser` crate — one language definition
(`code/grammars/twig/twig.grammar`) powers every implementation.

```dart
import 'package:coding_adventures_twig_parser/twig_parser.dart';

final program = parseTwig('(define (fact n) (if (= n 0) 1 (* n (fact (- n 1)))))');
print((program.forms[0] as Define).name);
// fact
```

## API

- `parseTwig(source)` parses into a typed `Program` (definitions
  and bare expressions plus optional module metadata).
- `tryParseTwig(source)` is the nullable twin: `null` instead of
  throwing, with idiomatic Dart nullability. Like the reference's
  `Result`-returning entry points, it is fully fallible — lexical
  errors become `null` too.
- `parseToAst(source)` is the lower-level entry: source into the
  generic grammar tree, before typed extraction.
- `createTwigParser(source)` returns the underlying `GrammarParser`
  with the Twig grammar and the recursion-depth guard
  (`maxRuleDepth` 120) enabled. It enforces the token/name budgets
  but not the paren pre-scan (only `parseToAst`/`parseTwig` run
  that), mirroring the reference.
- `emitTypeDeclarations(program)` lowers a parsed program to the
  language-agnostic `TypeDeclarations` (`.d.ts`-style) consumed by
  the generic type checker.
- Every failure throws the structured `TwigParseError`
  (message + 1-based line/column): lexer failures, grammar
  mismatches, budget refusals, and extractor shape errors alike.

## Deliberate divergences from the reference

- `Form` is a sealed class whose declaration payloads (`Define`,
  `TypeAlias`, `RecordDef`, `UnionDef`) extend it directly; only
  `ExprForm` wraps (an `Expr` is its own hierarchy). Dart has no
  enum-with-payloads; this keeps the public surface to exactly the
  reference's types plus the one unavoidable wrapper.
- The token and name budgets run as one pass over the lexer's
  output instead of two (same checks; only the trip order on
  doubly-over inputs can differ).
- `generatedNameBytes` saturates at Dart's max int (2^63−1) rather
  than u64max: Dart `int` cannot express the reference's
  saturation point. Both exceed the 1 MiB budget, so every
  accept/refuse decision agrees.
- The depth-guard regression tests run in-process (Dart is
  single-threaded, so the reference's thread-stack tests have no
  counterpart). Both measured boundaries match the reference
  exactly (apply 38/39, type-annotation 117/118 at cap 120).
