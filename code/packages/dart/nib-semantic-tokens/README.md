# coding_adventures_nib_semantic_tokens (Dart)

Semantic-token extraction for Nib: the lexer stream mapped to
editor-facing kinds (keyword, boolean, number, type, variable,
operator, punctuation). The Dart lane of the Rust
`nib-semantic-tokens` crate.

```dart
import 'package:coding_adventures_nib_semantic_tokens/nib_semantic_tokens.dart';

final toks = semanticTokens('fn f() { let x: u8 = 7; }');
print(toks.first.kind); // keyword
```

## API

- [semanticTokens] — lex and classify in document order.
- [tokensFrom] — classify a pre-tokenised stream.
- [classify] — map one lexer token to a kind (null skips).
- [SemanticToken] — line/column/length/kind.
- [TokenKind] — the seven kinds with LSP [mnemonic]s.

Porting notes: the reference matches first on the Rust
`TokenType` enum, then on grammar names; the Dart dep lane
carries a single string per token, which was probe-verified to
equal `effective_type_name()` on a full-grammar corpus, so the
two-level decision keys on that string identically — including
the reference's quirk that `==`/`!=`/`<=`/`>=` match nothing
(their `LE`/`GE`/`NE` arms are dead against this grammar).
Widths count Unicode scalars, like `chars().count()`.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 9 reference
  tests — ordering, keywords, booleans, numbers, types,
  variables, operators/punctuation, and mnemonics.
- **Edge** (`test/edge_test.dart`): 14 tests — value semantics,
  all keywords, every operator spelling, skipped compounds,
  punctuation, arrows, skips, positions, scalar widths,
  pre-tokenised input, and name-prefix corners.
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
