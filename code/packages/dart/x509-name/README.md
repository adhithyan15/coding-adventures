# coding_adventures_x509_name (Dart)

Bounded RFC 5280 distinguished names: the structural Name,
RDN, and attribute layers. Owns no DirectoryString
normalization, semantic name comparison, certificate-path
policy, or cryptographic authority. The Dart lane of the Rust
`x509-name` crate.

```dart
import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_name/x509_name.dart';

final decoder = Asn1Decoder();
final name = decodeX509Name(decoder, decoder.decodeExact(encoded));
```

## API

- [decodeX509Name] — decode one exact RDN sequence (ordered
  DER, bounded counts, translated offsets).
- [X509Name] — the value (`encoded`, `contents`, `rdnCount`,
  `attributeCount`, `isEmpty`, `getRdn`, `rdns`).
- [X509RelativeDistinguishedName] — one RDN view (`length`,
  `isEmpty`, `get`, `iter`).
- [X509AttributeTypeAndValue] — one attribute (`attributeType`,
  `value`).
- [X509NameError] ([NameStructure],
  [TooManyRelativeDistinguishedNames],
  [EmptyRelativeDistinguishedName], [TooManyAttributes],
  [UnsortedRelativeDistinguishedName], [InvalidAttribute]) —
  thrown on failure with the Name-local byte offset,
  mirroring the reference's `Result`.
- [X509AttributeTypeAndValueErrorKind] — the five
  attribute-level categories carried by [InvalidAttribute].
- [maxX509NameRdns]/[maxX509NameAttributes] — the framing
  constants (32, 64).

Porting notes: error renderings carry the reference's
`Display` text (Dart has a single rendering channel; both
reference renderings carry exactly the kind and offset); the
derived value-`Debug` shapes are intentionally not mirrored
(unpinned, nested, and byte-leaking by design). RDN ordering
compares encoded bytes strictly (equal neighbours allowed);
the tail of the comparator is unreachable for complete DER
elements and spelled `false` with the proof. Value equality
compares encoded bytes last: identical parses can still
differ in length framing.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 9
  reference tests (empty/multivalued names, RDN boundaries,
  sequence/set shapes, empty/unsorted RDNs, attribute
  fields, framing offsets, capacity bounds, shared limits,
  redaction) and pins every kind equality and rendering
  plus value equality.
- **Edge** (`test/edge_test.dart`): exact capacities and
  over-capacity offsets, ordering edges and resets,
  nested framing offsets, read-stage limits, and accessor
  domains.
- **Property** (`test/prop_test.dart`): 3 seeded properties
  over the in-lane `pbt` package (exact RDN-count binding,
  determinism, same-kind rendering stability).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (asserts totality,
  determinism, accessor agreement, and equality consistency);
  100% line coverage with all branches hit.
- **Differential**: twin Rust/Dart drivers over name
  fixtures and seeded random corpora agree verdict-for-verdict
  (see the warehouse notes).
