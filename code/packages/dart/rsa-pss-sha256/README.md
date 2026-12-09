# coding_adventures_rsa_pss_sha256 (Dart)

Exact RFC 8017 EMSA-PSS SHA-256 encoded-message validation for
one fixed profile: SHA-256, MGF1-SHA-256, a 32-byte salt, and
trailer field `0xbc`. The caller supplies one complete
recovered encoded message, public `emBits`, the expected
message digest, exact DB scratch storage, and a caller-owned
work ceiling. The Dart lane of the Rust `rsa-pss-sha256` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_rsa_pss_sha256/rsa_pss_sha256.dart';

final limits = RsaPssSha256Limits(256);
final scratch = Uint8List(223);
final validated = validateRsaPssSha256EncodedMessage(
    encodedMessage, 2047, expectedDigest, scratch, limits);
```

## API

- [validateRsaPssSha256EncodedMessage] — validate one exact
  encoded message (layout and scratch checks precede scratch
  mutation; scratch holds the public unmasked DB afterwards).
- [RsaPssSha256Limits] — the validated encoded-message ceiling
  shared by the layout and MGF1 stages.
- [RsaPssSha256LimitsError] ([Sha256LimitsLayout],
  [Sha256LimitsMaskGeneration]) /
  [RsaPssSha256Error] ([Sha256Layout],
  [DataBlockScratchLengthMismatch], [Sha256MaskGeneration],
  [Sha256InvalidPadding], [Sha256InvalidDelimiter],
  [Sha256HashMismatch]) — thrown on failure, mirroring the
  reference's `Result`s.
- [ValidatedRsaPssSha256EncodedMessage] — opaque evidence one
  message matched one digest (proves only the byte-level
  encoding; a later verifier must run the RSA public operation).
- [sha256DigestLength]/[sha256PssSaltLength] — framing
  constants (32, 32).

Porting notes: the `[u8; 32]` digest becomes a length-checked
`Uint8List` (wrong lengths throw [ArgumentError]); non-positive
ceilings and bit counts join the reference's zero channels
through the dependency lanes. Error renderings carry the
reference's `Display` text (Dart has a single rendering
channel; both reference renderings carry exactly the kind).
MGF1 cannot fail under these limits — the output is strictly
shorter than the shared ceiling — so no MGF1 catch exists; the
proof is commented at the call site. This library performs no
RSA arithmetic and grants no signature authority by itself.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 4 reference
  tests (independent RFC 8017 vector, pre-mutation rejection,
  padding/delimiter/hash rejection, limits/redaction) and pins
  every kind rendering, equality, and the nested limits shape.
- **Edge** (`test/edge_test.dart`): digest lengths, limits
  boundaries (0/65/66), all six layout wrap-through kinds,
  scratch sizing, and both sides of the unused-high-bits
  branch.
- **Property** (`test/prop_test.dart`): 5 seeded properties
  over the in-lane `pbt` package (limits bands, MGF1 domain
  edge, early-failure atomicity, determinism, same-kind
  rendering stability).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (raw and layout-structured
  modes; asserts totality, determinism, atomicity, and no
  dependency-error escape); 100% line coverage with all
  branches hit.
- **Differential**: twin Rust/Dart drivers over the reference
  vector, corruption variants, and seeded random corpora agree
  verdict-for-verdict (see the warehouse notes).
