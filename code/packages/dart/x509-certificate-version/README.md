# coding_adventures_x509_certificate_version (Dart)

Allocation-free RFC 5280 certificate version decoding: the
optional `[0] EXPLICIT Version` wrapper (v1 is the omitted
default). The Dart lane of the Rust
`x509-certificate-version` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_certificate_version/x509_certificate_version.dart';

final decoder = Asn1Decoder(Asn1Limits());
final root =
    decoder.decodeExact(Uint8List.fromList([0xa0, 0x03, 0x02, 0x01, 0x02]));
print(decodeExplicitX509CertificateVersion(decoder, root)); // v3
```

## API

- [decodeExplicitX509CertificateVersion] — decode one present
  wrapper (explicit v1 rejected, v2/v3 accepted, anything else
  unsupported).
- [X509CertificateVersion] — v1/v2/v3 with [asU8] and the
  [X509CertificateVersion.defaultVersion] constant.
- [X509CertificateVersionError]
  ([X509CertificateVersionErrorKind]: [Structure],
  [InvalidInteger], [ExplicitDefault], [UnsupportedVersion],
  plus the byte offset) — thrown on failure, mirroring the
  reference's `Result`.

Porting notes: the shared decoder threads through (limits and
element counts enforced across the wrapper and child).
Structural failures keep their kind and offset, including the
inner framing kind; wrapper framing offsets shift past the
wrapper header exactly like the reference. Error renderings
are byte-exact with the reference's `Display`.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 10 reference
  tests — the v1 default, v2/v3, explicit-default/unsupported/
  integer rejections, tag enforcement, wrapper child counts,
  child canonicality, shared limits, and redaction.
- **Edge** (`test/edge_test.dart`): 9 tests — exact message
  text, value semantics, enum shape, wrapper/integer offset
  shifts, two-byte values, long-form headers, and kind
  spelling tables.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — the single-byte value map,
  determinism, offset locality, and redaction.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame wrappers and
  the model asserts only-[X509CertificateVersionError]
  totality (framing failures surface unwrapped),
  determinism, and v2/v3-only acceptance.
- **Differential**: 2 × 1,000 generated wrappers (two seeds)
  against the Rust reference through twin drivers, comparing
  outcomes, versions, offsets, and renderings: zero
  mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
