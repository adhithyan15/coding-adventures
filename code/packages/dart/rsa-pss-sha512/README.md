# coding_adventures_rsa_pss_sha512 (Dart)

Exact RFC 8017 EMSA-PSS SHA-512 encoded-message validation for
one fixed profile: SHA-512, MGF1-SHA-512, a 64-byte salt, and
trailer field `0xbc`. The caller supplies one complete
recovered encoded message, public `emBits`, the expected
message digest, exact DB scratch storage, and a caller-owned
work ceiling. The Dart lane of the Rust `rsa-pss-sha512` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_rsa_pss_sha512/rsa_pss_sha512.dart';

final limits = RsaPssSha512Limits(256);
final scratch = Uint8List(191);
final validated = validateRsaPssSha512EncodedMessage(
    encodedMessage, 2047, expectedDigest, scratch, limits);
```

## API

- [validateRsaPssSha512EncodedMessage] — validate one exact
  encoded message (layout and scratch checks precede scratch
  mutation; scratch holds the public unmasked DB afterwards).
- [RsaPssSha512Limits] — the validated encoded-message ceiling
  shared by the layout and MGF1 stages.
- [RsaPssSha512LimitsError] ([Sha512LimitsLayout],
  [Sha512LimitsMaskGeneration]) /
  [RsaPssSha512Error] ([Sha512Layout],
  [DataBlockScratchLengthMismatch], [Sha512MaskGeneration],
  [Sha512InvalidPadding], [Sha512InvalidDelimiter],
  [Sha512HashMismatch]) — thrown on failure, mirroring the
  reference's `Result`s.
- [ValidatedRsaPssSha512EncodedMessage] — opaque evidence one
  message matched one digest (proves only the byte-level
  encoding; a later verifier must run the RSA public operation).
- [sha512DigestLength]/[sha512PssSaltLength] — framing
  constants (64, 64).

Porting notes: the `[u8; 64]` digest becomes a length-checked
`Uint8List` (wrong lengths throw [ArgumentError]); non-positive
ceilings and bit counts join the reference's zero channels
through the dependency lanes. Error renderings carry the
reference's `Display` text (Dart has a single rendering
channel; both reference renderings carry exactly the kind).
MGF1 cannot fail under these limits — the output is strictly
shorter than the shared ceiling — so no MGF1 catch exists; the
proof is commented at the call site. The hash comparison
consumes all 64 public bytes but makes no constant-time
guarantee (as documented by the reference). This library
performs no RSA arithmetic and grants no signature authority by
itself.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 4 reference
  tests (independent RFC 8017 vector, pre-mutation rejection,
  padding/delimiter/hash rejection, limits/redaction) and pins
  every kind rendering, equality, and the nested limits shape.
- **Edge** (`test/edge_test.dart`): digest lengths, limits
  boundaries (0/129/130), all six layout wrap-through kinds,
  scratch sizing, and both sides of the unused-high-bits
  branch (byte-aligned expectations confirmed against the Rust
  reference in the differential).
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
