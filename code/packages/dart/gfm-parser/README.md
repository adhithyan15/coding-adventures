# coding_adventures_gfm_parser (Dart)

GFM Markdown parser producing Document ASTs. The Dart lane of the Rust
`gfm-parser` crate — two-phase block/inline parsing into a `document-ast`
`DocumentNode`, including the TE04 extensions (strikethrough, task items,
tables, fenced code).

```dart
import 'package:coding_adventures_gfm_parser/gfm_parser.dart';

final doc = parse('# Hello\n\nWorld *with* emphasis.\n');
print(doc.children.length); // 2
```

## API

- `parse(markdown)` — the one-shot entry point returning a `DocumentNode`.
- Phase APIs: `parseBlocks` (structure + link refs), `parseInline`,
  `resolveDocument`; `LinkRefMap`/`LinkReference`/`FinalBlock` types.
- `Scanner` plus character helpers (`isAsciiPunctuation`,
  `isUnicodePunctuation`, `isUnicodeWhitespace`, `normalizeLinkLabel`,
  `normalizeUrl`) and entity decoders (`decodeEntities`, `decodeEntity`).
- Unicode data: `unicode_tables.dart` (General Category P*/S* ranges,
  Unicode 15.0.0), `lowercase.dart` (Rust `to_lowercase` overrides),
  `alnum.dart` (Rust `is_alphanumeric` ranges) — all machine-extracted
  and probe-verified over every scalar.

## Deliberate divergences from the reference

- The reference aborts on mid-sequence slicing (backslash escapes and
  byte-scans meeting multibyte text); this lane throws a catchable
  `StateError` at the same points. The differential treats Rust-panic
  and Dart-StateError as agreement (both refuse).
- TE04's `fenced_block{name, info, value}` node postdates the reference
  crate: like the reference, fences lower to `code_block{language,
  value}` (language is the first info word). The TE04 fence cases pin
  that shared behavior instead of the aspirational node.
- `u32::from_str_radix` edges (no `-`, no whitespace, u32 range) are
  spelled explicitly since Dart's `tryParse` differs.

## Validation

- **Unit**: all 33 reference tests, mirrored test-for-test (entities,
  scanner, block, inline).
- **Differential** (Rust-vs-Dart AST dumps): 652/652 CommonMark 0.31.2
  spec examples plus all 16 TE04 sources identical; hostile corpus
  agrees including the panic class.
- **TE04 oracle** (`test/te04_test.dart`): 12/12 non-fence cases match
  `expected_ast` byte-for-byte; 4 fence cases pin reference behavior.
- **Unicode probes**: punctuation (1.1M scalars), lowercase (1.1M),
  alnum (1.1M) — zero mismatches.
- **Property** (`test/properties_test.dart`): 5 seeded properties over
  the in-lane `pbt` package.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration hostile campaign
  over the in-lane `fuzz` package.
- **Coverage**: 100% lines, branches, and functions.
