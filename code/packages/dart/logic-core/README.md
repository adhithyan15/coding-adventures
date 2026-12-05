# coding_adventures_logic_core (Dart)

Terms, logic variables, substitutions, and first-order unification — the
semantic core of a logic VM. The Dart lane of the Rust `logic-core` crate,
over the in-lane `bignum-core` decimals.

```dart
import 'package:coding_adventures_logic_core/logic_core.dart';

final x = freshVar('X');
final query = compound('father', [atom('homer'), VarTerm(x)]);
final fact = compound('father', [atom('homer'), atom('bart')]);
final s = unify(query, fact, Substitution.empty())!;
print(s.walkVar(x)); // bart
```

## API

- `Term`: `AtomTerm`, `NumTerm` (`IntNumber`/`FloatNumber`/`ExactNumber`,
  kept variant-distinct so `1`, `1.0`, and `Exact(1.0)` never unify),
  `StrTerm`, `VarTerm`, `CompoundTerm` — with `atom`/`intTerm`/`float`/
  `exact`/`string`/`compound`/`logicList` builders.
- `LogicVar` / `freshVar(name)`: id-identity variables; the display name
  is cosmetic.
- `Substitution`: `empty`/`extend`/`walk`/`walkVar` (extensions return new
  values; `isEmpty`/`length` introspection).
- `unify(a, b, subst)`: first-order unification with the occurs-check
  (`X = f(X)` fails); returns the extended substitution or `null`.
- Display: atoms bare, strings Rust-debug-quoted, compounds in functional
  form, floats in Rust `{}` notation, exact decimals through their `f64`
  canonical form within 17 significant digits and fully past it.

## Deliberate divergences from the reference

- `int()` is renamed `intTerm` and `var()` is renamed `freshVar`: both
  collide with Dart reserved words / core type names.
- String display reuses the engine's verified `escapeDebug` table via a
  `grammar-tools` dependency (the reference crate predates that table);
  rendering is byte-identical either way.
- `Substitution` exposes `isEmpty`/`length` getters (mirroring the in-crate
  access the reference tests enjoy) and a debug `toString`.
- `hashCode` is implemented consistently with `==` throughout (the
  reference derives only `PartialEq`, which Dart pairs with hashing).

## Validation

- **Unit** (`test/logic_core_test.dart`): all 18 reference tests,
  mirrored test-for-test.
- **Float battery** (`test/float_display_test.dart`): 29 doubles pinned
  byte-for-byte to `rustc`-probed Rust `{}` output.
- **Extras** (`test/extras_test.dart`): value semantics, display edges,
  and every unify/occurs arm.
- **Property** (`test/properties_test.dart`): 8 seeded properties over
  the in-lane `pbt` package — unification laws, substitution purity,
  variant distinctness, the exact-display superset property.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration hostile campaign
  over the in-lane `fuzz` package; unification/display are total, so it
  asserts determinism, reflexivity, and walk-idempotence.
- **Coverage**: 100% lines, branches, and functions.
