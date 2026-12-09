# coding_adventures_x509_validity (Dart)

RFC 5280 certificate Validity values: the ordered two-time
interval with inclusive-endpoint classification. Owns neither
a clock nor the rest of the certificate schema. The Dart lane
of the Rust `x509-validity` crate.

```dart
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_validity/x509_validity.dart';

final decoder = Asn1Decoder();
final validity =
    decodeX509Validity(decoder, decoder.decodeExact(encoded));
```

## API

- [decodeX509Validity] — decode one exact sequence (ordered
  endpoints, no trailing fields).
- [X509Validity] — the interval (`notBefore`, `notAfter`,
  `classify` with inclusive endpoints).
- [X509ValidityStatus] — the three classifications.
- [X509ValidityError] ([ValidityStructure],
  [MissingNotBefore], [MissingNotAfter],
  [ValidityTrailingElement], [InvalidNotBefore],
  [InvalidNotAfter], [InvertedRange]) — thrown on failure
  with the list-local byte offset, mirroring the reference's
  `Result`.

Porting notes: the dependency lanes keep their Rust `{:?}`
spellings library-private, so payload kinds re-spell them
here through exhaustive switches (a new dependency kind is a
compile error, never a silent mis-rendering). Error
renderings carry the reference's `Display` text (Dart has a
single rendering channel; both reference renderings carry
exactly the kind and offset); the value rendering nests the
time lane's `Debug` mirror byte-exactly. The trailing
`finish` call has no catch: the cursor just reported empty,
so it cannot fail in either language.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 10
  reference tests (endpoint spellings, inclusive
  classification, equal endpoints, inversion, root shape,
  field counts, field attribution, shared limits, framing
  offsets, redaction) and pins every kind rendering and
  equality plus value rendering and equality.
- **Edge** (`test/edge_test.dart`): every failure offset,
  truncated trailing reads, before-side translation,
  pre-2050 endpoints, inversion offsets, mixed-encoding
  classification, and the status shape.
- **Property** (`test/prop_test.dart`): 4 seeded properties
  over the in-lane `pbt` package (ordered pairs,
  inversion offsets, determinism, same-kind rendering
  stability).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (asserts totality,
  determinism, interval order, endpoint classification, and
  equality consistency); 100% line coverage with all branches
  hit.
- **Differential**: twin Rust/Dart drivers over validity
  fixtures and seeded random corpora agree verdict-for-verdict
  (see the warehouse notes).
