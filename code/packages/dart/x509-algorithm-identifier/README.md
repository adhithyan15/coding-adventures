# coding_adventures_x509_algorithm_identifier (Dart)

Allocation-free generic RFC 5280 AlgorithmIdentifier decoding:
the OID-plus-optional-parameters container, with no algorithm
registry. The Dart lane of the Rust
`x509-algorithm-identifier` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_algorithm_identifier/x509_algorithm_identifier.dart';

final decoder = Asn1Decoder(Asn1Limits());
final root = decoder.decodeExact(Uint8List.fromList(encoded));
final value = decodeX509AlgorithmIdentifier(decoder, root);
print(value.algorithm.arcs); // [1, 2, 840, ...]
```

## API

- [decodeX509AlgorithmIdentifier] — decode one sequence (OID
  required, one optional parameters element, nothing else).
- [X509AlgorithmIdentifier] — the borrowed [algorithm] OID and
  optional [parameters] element.
- [X509AlgorithmIdentifierError]
  ([X509AlgorithmIdentifierErrorKind]: [Structure],
  [MissingAlgorithm], [InvalidAlgorithm], [TrailingElement],
  plus the byte offset) — thrown on failure, mirroring the
  reference's `Result`.

Porting notes: the shared decoder threads through (limits and
element counts enforced across the sequence and children).
Structural failures keep their kind and offset, including the
inner framing kind; child framing offsets shift past the value
start exactly like the reference. Error renderings are
byte-exact with the reference's `Display`.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 9 reference
  tests — absent/present parameters, tag enforcement, OID
  validity, inherited limits, whole-element offsets, trailing
  children, shared limits, and redaction.
- **Edge** (`test/edge_test.dart`): 9 tests — exact message
  text, value semantics, offset arithmetic, one-byte OIDs,
  nested parameters, and wrapper tag enforcement.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — first-arc decoding, trailing
  rejection, determinism, and redaction.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame sequences
  and the model asserts only-[X509AlgorithmIdentifierError]
  totality (framing failures surface unwrapped),
  determinism, and well-formed acceptance.
- **Differential**: 2 × 1,000 generated sequences (two seeds)
  against the Rust reference through twin drivers, comparing
  outcomes, OIDs, offsets, and renderings: zero mismatches.
  Outer-framing failures compare by shape (both sides must
  fail) rather than kind: the dep lanes diverge once on
  check order for a declared length in (2^63, 2^64), which is
  their territory, not this lane's.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
