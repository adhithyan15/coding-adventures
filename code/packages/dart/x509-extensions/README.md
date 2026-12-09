# coding_adventures_x509_extensions (Dart)

Bounded RFC 5280 Extensions sequences: a non-empty, unique-OID
sequence of already generic extensions. Owns no extension
registry, certificate policy, or cryptographic authority. The
Dart lane of the Rust `x509-extensions` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_extensions/x509_extensions.dart';

final decoder = Asn1Decoder();
final root = decoder.decodeExact(encoded);
final extensions = decodeX509Extensions(decoder, root);
```

## API

- [decodeX509Extensions] — decode one exact sequence (at most
  [maxX509Extensions] entries, duplicate OIDs rejected).
- [X509Extensions] — the bounded ordered value (`length`,
  `isEmpty`, `get`, `iter`; content equality includes the
  value-element depth, exactly like the reference's derived
  `PartialEq` over `Asn1ContainerContext { depth }`).
- [X509ExtensionsError] ([Structure], [ExtensionsEmpty],
  [TooManyExtensions], [InvalidExtension],
  [DuplicateExtensionId]) — thrown on failure with the
  list-local byte offset, mirroring the reference's `Result`.
- [maxX509Extensions] — the framing constant (64).

Porting notes: the dependency lanes keep their Rust `{:?}`
spellings library-private, so payload kinds re-spell them
here through exhaustive switches (a new dependency kind is a
compile error, never a silent mis-rendering). A present
`asn1Kind` companion marks exactly the payload-carrying
`InvalidExtension` variants. Error renderings carry the
reference's `Display` text (Dart has a single rendering
channel; both reference renderings carry exactly the kind and
offset). The reference's derived value-`Debug` (the full
64-slot array plus nested OID metadata) is intentionally not
mirrored: it is unpinned by its own suite and leaks extension
bytes by design.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 10 reference
  tests (wire order, exact capacity, empty rejection,
  root-shape rejection, over-capacity, duplicates, nested
  offsets, whole-list framing offsets, shared limits,
  redaction) and pins every kind rendering and equality plus
  depth-sensitive value equality.
- **Edge** (`test/edge_test.dart`): read-before-count and
  count-before-duplicate orderings, read-stage limit errors,
  all four extension-level failure translations, duplicate
  placement, OID adjacency, accessor domains, and the
  capacity constant.
- **Property** (`test/prop_test.dart`): 4 seeded properties
  over the in-lane `pbt` package (wire-order agreement with
  duplicate-offset proofs, exact capacity binding,
  determinism, same-kind rendering stability).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (asserts totality,
  determinism, accessor agreement, and equality consistency);
  100% line coverage with all branches hit.
- **Differential**: twin Rust/Dart drivers over extension
  fixtures and seeded random corpora agree verdict-for-verdict
  (see the warehouse notes).
