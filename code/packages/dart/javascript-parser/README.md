# coding_adventures_javascript_parser (Dart)

JavaScript parser backed by compiled ECMAScript parser grammars
(es1 through es2025), with ASI, early errors, and a typed-AST
bridge. The Dart lane of the Rust `javascript-parser` crate — one
language definition per edition
(`code/grammars/ecmascript/es*.grammar`) powers every
implementation.

```dart
import 'package:coding_adventures_javascript_parser/javascript_parser.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';

final program = parseJavascriptProgram('let x = 1;', EsVersion.es2025);
print(program.body.length); // 1
```

## API

- `parseJavascript(source, version)` takes a version string (`'es1'`
  … `'es2025'`); unknown versions throw `UnknownJavascriptVersion`.
  No ASI, no early-error check.
- `parseJavascriptTyped(source, version)` takes an `EsVersion`
  directly: Phase-1 ASI plus the redeclaration early-error check,
  returning the post-ASI CST.
- `parseJavascriptProgram(source, version)` runs the full pipeline
  — CST plus the typed-AST bridge — returning a `jsast.Program`.
- `parseJavascriptCstBounded(source, version)` is the IIR-facing
  pipeline: STAR_STAR tokens refused before parsing, ASI applied,
  flat-chain spines width-bounded.
- `grammarToProgram(node, version)` lowers a `program`-rooted CST
  to a `jsast.Program`. Valid-but-uncovered syntax throws
  `BridgeError` with `isUnsupportedSyntax == true` (callers fall
  back to WHITESPACE_ONLY output); anything else is a
  bridge/grammar mismatch bug (`isUnsupportedSyntax == false`).
- `parseJavascriptTypedWithCv` / `parseJavascriptWithCv` /
  `ProgramWithCv` carry correlation-vector plumbing through the
  same pipelines.
- `checkEarlyErrors` / `checkFunctionErrors` expose the
  early-error passes; `parseWithAsi`, `asiInsertionPoints`, and
  `restrictedInsertionPoints` expose ASI.
- `supportedVersions` and `defaultEsVersion` (`es2025`) mirror the
  reference constants.

## Deliberate divergences from the reference

- Failures throw instead of returning `Result`: unknown versions
  throw `UnknownJavascriptVersion` (same message text); lex
  failures propagate the engine's structured `LexerError`;
  parse/early-error failures throw the `'JavaScript parse failed:
  …'` string wrapper (same text the reference returns).
- The bridge throws `BridgeError` (an `Exception` with an
  `isUnsupportedSyntax` flag) instead of returning
  `Result<_, BridgeError>`; matching on the two Rust variants maps
  to catching and testing the flag.
- Dart `Token`s carry the kind as the grammar token-name string
  (`NAME`, `NUMBER`, `STRING`, `KEYWORD`, `BIGINT`, `REGEX`,
  `TEMPLATE_*`, …) rather than the reference's
  `TokenType`/`type_name` pair; the bridge switches on that string.
- `splitRegexLiteral` is public within `src/` (not barrel-exported)
  so the mirror suite can unit-test it directly, as the reference
  does with in-module tests.
- This lane required a shared-engine fix, committed separately on
  this branch: `Token.cv` (an optional per-token
  correlation-vector id, null on the non-CV path). The engine
  suites stay green.
- Exact JSON round-trip equality is not asserted: serde's untagged
  `ProgramItem` tries `Statement` first, so a top-level
  declaration normalizes on the first deserialize trip (and the
  Dart `fromJson` routes the other way — a js-ast follow-up is
  tracked in the factory notes). The lane pins the true property
  instead: one trip reaches a fixed point.
