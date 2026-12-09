# coding_adventures_vis_geometric_estimation (Dart)

VIS03 affine/homography estimation from point correspondences:
exact 3×3 transforms from minimum point sets. The Dart lane of
the Rust `vis-geometric-estimation` crate.

```dart
import 'package:coding_adventures_vis_geometric_estimation/vis_geometric_estimation.dart';

// A translation by (10, 5).
final m = estimateAffine(
  [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)],
  [(10.0, 5.0), (11.0, 5.0), (10.0, 6.0)],
);
print(m[0][2]); // 10.0
```

## API

- [estimateAffine] — the affine map from exactly 3
  correspondences.
- [estimateHomography] — the DLT homography (`h33 = 1`) from
  exactly 4 correspondences.
- [EstimationError] ([WrongPointCount], [Degenerate]) — thrown
  on failure, mirroring the reference's `Result`.

Porting notes: the DLT construction transcribes
operator-for-operator; all arithmetic funnels through the
`matrix` lane's `solve` (the warehoused solve extension this
lane promotes after). `Degenerate` carries `solve`'s message
unchanged. Error renderings are diagnostic-only — the
reference pins no error text.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 12 reference
  tests — identity/translation/rotation recovery, collinear/
  coincident rejection, count rules, perspective round-trips,
  affine-homography agreement, and empty inputs.
- **Edge** (`test/edge_test.dart`): 10 tests — value semantics,
  exact message passthrough, count corners, matrix shapes,
  interpolation, the docs example, reflection, and near-
  collinear inputs.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — translation recovery,
  interpolation, count determinism, and homography identity.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build
  correspondences and the model asserts only-
  [EstimationError] totality, determinism, and matrix shape.
- **Differential**: 2 × 1,000 generated systems (two seeds)
  against the Rust reference through twin drivers, comparing
  matrices bit-for-bit and errors structurally: zero
  mismatches. NaN payloads compare normalized (any NaN equals
  any NaN): IEEE 754 leaves NaN signs/payloads
  implementation-defined, and the two compilers legitimately
  propagate different NaN bits through identical operations —
  every non-NaN bit agrees exactly.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
