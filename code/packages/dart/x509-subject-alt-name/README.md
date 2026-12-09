# coding_adventures_x509_subject_alt_name (Dart)

Bounded RFC 5280 Subject Alternative Name values: one
extension's DNS and IP identities for a separate identity
matcher. Grants no certificate-path, trust-root, or TLS
authority. The Dart lane of the Rust
`x509-subject-alt-name` crate.

```dart
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_subject_alt_name/x509_subject_alt_name.dart';

final decoder = Asn1Decoder();
final generic =
    decodeX509Extension(decoder, decoder.decodeExact(encoded));
final san = decodeSubjectAltName(decoder, generic);
```

## API

- [decodeSubjectAltName] — decode one extension (at most
  [maxGeneralNames] names, DNS/IP retained, the rest opaque).
- [SubjectAlternativeName] — the value (`dnsNames`,
  `ipAddresses`, `length`, `isEmpty`, `opaqueNames`).
- [X509IpAddress] — one 4- or 16-octet identity (`octets`,
  `isV4`, `isV6`).
- [SubjectAltNameError] ([WrongExtensionId],
  [SanStructure], [SanEmpty], [TooManyNames],
  [InvalidGeneralNameTag], [EmptyGeneralName],
  [InvalidIa5Name], [InvalidIpAddressLength],
  [InvalidRegisteredId]) — thrown on failure with the
  encapsulated-value-local offset, mirroring the reference's
  `Result`.
- [subjectAltNameOid]/[maxGeneralNames] — the framing
  constants (2.5.29.17, 256).

Porting notes: error renderings carry the reference's
`Display` text (Dart has a single rendering channel; both
reference renderings carry exactly the kind and offset); the
value rendering mirrors the reference's redacted counts-only
`Debug` byte-exactly. The octet-string re-check is
infallible after tag validation and the trailing `finish`
cannot fail on an exhausted cursor, so neither carries a
catch (both are unreachable in the reference too).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 14
  reference tests (identity retention and counts,
  criticality, matcher input shapes, wrong extension,
  sequence shape, capacity, tag forms, empty names, IA5
  validation, IP lengths, registered IDs, framing offsets,
  shared limits, redaction) and pins every kind equality
  and rendering plus address equality.
- **Edge** (`test/edge_test.dart`): rfc822Name validation,
  registeredID retention, relative DNS order, constructed
  mismatches, unknown numbers, and address comparison.
- **Property** (`test/prop_test.dart`): 4 seeded properties
  over the in-lane `pbt` package (identity round-trips,
  exact capacity binding, determinism, same-kind rendering
  stability).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (asserts totality,
  determinism, count consistency, and address shapes); 100%
  line coverage with all branches hit.
- **Differential**: twin Rust/Dart drivers over extension
  fixtures and seeded random corpora agree verdict-for-verdict
  (see the warehouse notes).
