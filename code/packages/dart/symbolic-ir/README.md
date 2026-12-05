# coding_adventures_symbolic_ir

Universal symbolic expression IR shared by CAS frontends. Dart lane
of `symbolic-ir`, ported from
[`code/packages/rust/symbolic-ir`](../../rust/symbolic-ir).

The reference crate is dependency-free and this port is too: the core
library has zero dependencies.

## Quick start

```dart
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart';

void main() {
  // x^2 + 2*x + 1
  final x = sym('x');
  final expr = apply(sym(add), [
    apply(sym(pow), [x, intNode(2)]),
    apply(sym(mul), [intNode(2), x]),
    intNode(1),
  ]);
  print(expr); // Add(Pow(x, 2), Mul(2, x), 1)
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `IRNode::{Symbol,Integer,…}` | `SymbolNode`, `IntegerNode`, … | sealed hierarchy; `*Node` suffix (bare `Integer`/`Float` mislead in Dart) |
| `IRApply` | same name | head plus copied args |
| `IRNode::rational` | static `IRNode.rational` | BigInt normalization (exact at min-int64); collapses at denom 1; `StateError` on zero with the exact text |
| `sym` / `rat` / `flt` / `apply` | same names | identical shapes |
| `int` / `str_node` | `intNode` / `strNode` | bare `int` is the Dart integer type |
| float `==`/hash by bits | same via typed-data views | identical NaNs equal; `0.0 ≠ -0.0` |
| `Display` | `toString` | exact, including Rust float-`Debug` rendering (scientific iff E < −4 or E ≥ 16, no `+`, forced `.0`) and unescaped `Str` quotes |
| `ADD` … `CHEBYSHEV_U` | `add` … `chebyshevU` (`if_`) | same 40 strings; lowerCamelCase |
| private `gcd` | none (BigInt inside `rational`) | observable behavior pinned behaviorally |

Min-int64 rational corners match release-mode wrapping (debug-mode
Rust panics on those negations instead).

## Errors

`IRNode.rational` throws `StateError` on a zero denominator with the
reference's exact text. Everything else is total.

## Development

```sh
dart pub get
dart format --set-exit-if-changed .
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage \
  --function-coverage --fail-under=95
```

Property tests live in `test/properties_test.dart` (in-lane `pbt`,
fixed seeds); the hostile-input campaign in `test/fuzz_test.dart`
(in-lane `fuzz`, fixed seed). Both are deterministic: same code, same
results, every run.
