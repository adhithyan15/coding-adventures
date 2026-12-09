# coding_adventures_oct_semantic_tokens (Dart)

Semantic-token extraction for Oct: the lexer stream mapped to
editor-facing kinds (keyword, intrinsic, boolean, number, type,
variable, operator, punctuation, comment). The Dart lane of the
Rust `oct-semantic-tokens` crate.

```dart
import 'package:coding_adventures_oct_semantic_tokens/oct_semantic_tokens.dart';

final toks = semanticTokens('fn f() { out(1, 0); }');
print(toks.map((t) => t.kind)); // (keyword, ..., intrinsic, ...)
```

## API

- [semanticTokens] — lex and classify in document order.
- [tokensFrom] — classify a pre-tokenised stream.
- [classify] — map one lexer token to a kind (null skips).
- [SemanticToken] — line/column/length/kind.
- [TokenKind] — the nine kinds with LSP [mnemonic]s
  (intrinsics read `macro`).

Porting notes: the reference matches first on the Rust
`TokenType` enum, then on grammar names; the Dart dep lane
carries a single string per token, which was probe-verified to
equal `effective_type_name()` on a full-grammar corpus, so the
two-level decision keys on that string identically. Unlike its
Nib sibling, this table names `EQ_EQ`/`NEQ`/`LEQ`/`GEQ` as
operators; the oct lexer rejects `*`/`/`/`%` outright and
skips `//` comments as trivia (all verified against the Rust
dep lane).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 10 reference
  tests — ordering, keywords, intrinsics, booleans, numbers,
  types, variables, operators/punctuation, mnemonics, and
  keyword/intrinsic separation.
- **Edge** (`test/edge_test.dart`): 17 tests — value semantics,
  all keywords/intrinsics, operator tables, rejected
  spellings, skipped comments, punctuation, skips, positions,
  pre-tokenised input, and type/keyword corners.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — document order, mnemonic
  stability, pre-tokenised equivalence, and determinism.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build sources
  and the model asserts totality, determinism, and
  well-formed positions.
- **Differential**: 2 × 1,000 generated sources (two seeds)
  against the Rust reference through twin drivers, comparing
  every token's position, width, and kind: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
