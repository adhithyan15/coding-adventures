# coding_adventures_x509_time (Dart)

RFC 5280 certificate and OCSP time values: exact UTCTime and
GeneralizedTime spelling, century, tag-selection, and calendar
rules. Keeps validity's 1950/2050 tag-selection rule separate
from the tag-strict GeneralizedTime syntax for OCSP
timestamps, and never asks a clock whether an instant is
current. The Dart lane of the Rust `x509-time` crate.

```dart
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_time/x509_time.dart';

final time = decodeX509Time(Asn1Decoder().decodeExact(encoded));
```

## API

- [decodeX509Time] — decode one UTCTime or GeneralizedTime
  element (GeneralizedTime reserved for 2050+).
- [decodeX509GeneralizedTime] — decode one tag-strict
  GeneralizedTime (any year, for OCSP).
- [X509Time] — the validated value (plain calendar fields,
  `compareFields`, content equality).
- [X509TimeEncoding] — the carrying alternative.
- [X509TimeError] (10 payload-free kinds) — thrown on
  failure with the local field offset, mirroring the
  reference's `Result`.

Porting notes: error renderings carry the reference's
`Display` text (Dart has a single rendering channel; both
reference renderings carry exactly the kind and offset); the
value rendering mirrors the reference's derived `Debug`
byte-exactly. Two-digit groups always fit, so the reference's
`u8::try_from` has no Dart counterpart; the unreachable
month catch-all is spelled as a final else with every branch
taken by some calendar month.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 12
  reference tests (century resolution, 2050 rule, OCSP
  years, tag/shape strictness, leap rules, field exposure,
  field boundaries, tag exactness, BER rejection, ordering,
  redaction, first-field-wins) and pins every kind equality
  and rendering plus value equality and rendering.
- **Edge** (`test/edge_test.dart`): every month, per-field
  comparison outcomes, encoding-blind comparison,
  non-universal and high tags, century pivots, century leap
  rules, year extremes, day edges, and per-field offsets in
  both encodings.
- **Property** (`test/prop_test.dart`): 4 seeded properties
  over the in-lane `pbt` package (UTC round-trips, day
  calendar, comparison order, same-kind rendering stability).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (asserts totality,
  determinism, field ranges, and comparison reflexivity);
  100% line coverage with all branches hit.
- **Differential**: twin Rust/Dart drivers over time
  fixtures and seeded random corpora agree verdict-for-verdict
  (see the warehouse notes).
