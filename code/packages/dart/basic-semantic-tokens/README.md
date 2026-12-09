# coding_adventures_basic_semantic_tokens (Dart)

Semantic-token extraction for Dartmouth BASIC: the lexer stream
mapped to editor-facing kinds (label, keyword, number, string,
variable, function, operator, punctuation). The Dart lane of the
Rust `basic-semantic-tokens` crate.

```dart
import 'package:coding_adventures_basic_semantic_tokens/basic_semantic_tokens.dart';

final toks = semanticTokens('10 LET A = 42\n');
print(toks.map((t) => t.kind)); // (label, keyword, variable, ...)
```

## API

- [semanticTokens] — lex and classify in document order.
- [tokensFrom] — classify a pre-tokenised stream.
- [classify] — map one lexer token to a kind (null skips).
- [SemanticToken] — line/column/length/kind.
- [TokenKind] — the nine kinds with LSP [mnemonic]s.

Porting notes: the reference matches first on the Rust
`TokenType` enum, then on grammar names; the Dart dep lane
carries a single string per token, which was probe-verified to
equal `effective_type_name()` on a full-grammar corpus, so the
two-level decision keys on that string identically. Verified
dep facts: `=`/`<=`/`>=`/`<>`/`<`/`>` arrive as
EQ/LE/GE/NE/LT/GT, strings arrive quote-stripped, `REM`
payloads never surface, and `:` is rejected by the grammar.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 9 reference
  tests — ordering, line numbers/keywords, strings,
  variables/numbers, builtins, operators, empty input,
  mnemonics, and in-line order.
- **Edge** (`test/edge_test.dart`): 14 tests — value semantics,
  the operator/builtin/userfn/keyword/punctuation tables,
  quote stripping, scalar widths, skips, positions,
  pre-tokenised input, and REM payloads.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — document order, mnemonic
  stability, pre-tokenised equivalence, and determinism.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build sources
  and the model asserts totality, determinism, and
  well-formed positions.
- **Differential**: 2 × 1,000 generated programs (two seeds)
  against the Rust reference through twin drivers, comparing
  every token's position, width, and kind: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
