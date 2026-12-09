# coding_adventures_x509_name_comparison (Dart)

Data-driven RFC 5280 distinguished-name comparison: ordered
RDN sequences of unordered attribute sets with caller-owned
value semantics. Decodes nothing itself; establishes no
trust. The Dart lane of the Rust `x509-name-comparison` crate.

```dart
import 'package:coding_adventures_x509_name_comparison/x509_name_comparison.dart';

final equal = compareX509NamesBy(left, right, (l, r) => ...);
```

## API

- [compareX509NamesBy] — compare two decoded names (RDN
  order significant, attribute order within an RDN not).

Porting notes: the 64-member match bitmask uses a Dart `int`;
bit 63 wraps negative on overflow, which is harmless because
only bitwise `&`, `|`, and `!= 0` observe it (all exact under
two's-complement wraparound). The callback may run more than
once per left attribute and must implement a stable
equivalence relation.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 7
  reference tests (sequence order, count/size short-circuits,
  OID gating, order-independent multivalued matching with
  exact call counts, repeated-type distinctness, empty
  equality, the 64-attribute bound) and pins
  different-length OID gating.
- **Edge** (`test/edge_test.dart`): ordered-match call
  counts, rotation re-probing, reflexivity, and symmetry.
- **Property** (`test/prop_test.dart`): 3 seeded properties
  over the in-lane `pbt` package (agreement with an
  independent sort-based multiset model, symmetry,
  reflexivity).
- **Fuzz** (`test/fuzz_test.dart`): a 2,000-iteration campaign
  over the in-lane `fuzz` package (asserts totality,
  determinism, symmetry, and reflexivity); 100% line coverage
  with all branches hit.
- **Differential**: twin Rust/Dart drivers over name-pair
  fixtures and seeded random corpora agree verdict-for-verdict
  (see the warehouse notes).
