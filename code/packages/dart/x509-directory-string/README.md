# coding_adventures_x509_directory_string (Dart)

Bounded RFC 5280 DirectoryString values: the five
alternatives with validated Unicode scalar iteration for
four of them. TeletexString stays opaque because this layer
owns no T.61 mapping. The Dart lane of the Rust
`x509-directory-string` crate.

```dart
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_directory_string/x509_directory_string.dart';

final value =
    decodeX509DirectoryString(Asn1Decoder().decodeExact(encoded));
```

## API

- [decodeX509DirectoryString] — decode one framed value.
- [X509DirectoryString] — the validated value (`encoding`,
  `contents`, `unicodeScalars`, content equality).
- [X509DirectoryStringEncoding] — the five alternatives.
- [compareX509DirectoryStringsByScalar] — exact
  scalar-sequence comparison across supported encodings
  (refuses TeletexString).
- [X509DirectoryStringError] (8 payload-free kinds) /
  [X509DirectoryStringComparisonError] — thrown on failure,
  mirroring the reference's `Result`s.

Porting notes: UTF-8 validity is decided by a hand-rolled
validator mirroring `str::from_utf8`'s `valid_up_to` (always
the invalid sequence's start, probed against the Rust
standard library), because Dart's decoder neither reports
offsets nor preserves a leading BOM (re-attached here as
U+FEFF). Every permitted PrintableString octet is ASCII, so
the reference's second UTF-8 check has no Dart counterpart.
Error renderings carry the reference's `Display` text (Dart
has a single rendering channel; both reference renderings
carry exactly the kind and offset). The derived value-`Debug`
is intentionally not mirrored: string escaping needs Rust's
Unicode tables and it is unpinned by the reference suite.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 9
  reference tests (five alternatives, tag/empty rejection,
  UTF-8/printable validation, Universal/BMP width and
  scalars, cross-encoding scalars, comparison sensitivity,
  Teletex refusal, supplementary scalars) and pins every
  kind equality and rendering plus value and comparison
  equality.
- **Edge** (`test/edge_test.dart`): the probed UTF-8
  validity table, BOM preservation, printable boundaries,
  fixed-width scalar boundaries, iteration order, and
  one-sided Teletex refusal.
- **Property** (`test/prop_test.dart`): 4 seeded properties
  over the in-lane `pbt` package (printable round-trips,
  fixed-width agreement, comparison laws, same-kind
  rendering stability).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (asserts totality,
  determinism, scalar validity, and comparison reflexivity);
  100% line coverage with all branches hit.
- **Differential**: twin Rust/Dart drivers over string
  fixtures and seeded random corpora agree verdict-for-verdict
  (see the warehouse notes).
