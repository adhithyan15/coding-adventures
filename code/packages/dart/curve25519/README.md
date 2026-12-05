# coding_adventures_curve25519

Curve25519 field arithmetic and X25519 Diffie-Hellman (RFC 7748).
Dart lane of `curve25519`, ported from
[`code/packages/rust/curve25519`](../../rust/curve25519).

The reference crate is dependency-free and this port is too: the core
library has zero dependencies.

## Quick start

```dart
import 'dart:typed_data';
import 'package:coding_adventures_curve25519/curve25519.dart';

void main() {
  final secret = Uint8List.fromList(List<int>.filled(32, 0x42));
  final publicKey = x25519PublicKey(secret);
  print(publicKey.length); // 32
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `Scalar` / `MontgomeryPoint` | `Uint8List` aliases | length validated (32 bytes) since Dart cannot alias fixed sizes |
| `X25519_BASEPOINT` | `x25519Basepoint` getter | fresh copy per access (the const is immutable) |
| `Fe([u64; 5])` | `Fe` with `List<int>` limbs | mutable (the swap updates in place); `Copy` modeled by fresh copies |
| `Fe::ZERO/ONE/ED25519_D/D2` | static getters | fresh copies, never shared |
| `from_bytes` / `to_bytes` | same names | overlapping-window loads via BigInt (exact past int64) |
| `fe_add` … `fe_cswap` | `feAdd` … `feCswap` | schoolbook products in BigInt (the `i128` path), low-bit mask select |
| `black_box` | omitted | compile-time barrier with no runtime behavior |
| `fe_carry_reduce` / `fe_reduce_full` | private ports | identical passes, masks, and borrow chains |
| `x25519` / `x25519_checked` / `x25519_public_key` | `x25519` / `x25519Checked` / `x25519PublicKey` | same clamping, ladder, and affine ending |

NOTE ON RFC ERRATUM (carried from the reference): RFC 7748 §6.1
lists Alice's private key as `77076d0a...` with public key
`8520f009...`, but `x25519(77076d0a..., 9)` is `d5f22539...`,
verified by libsodium. The tests pin the libsodium-verified values.

## Errors

Fixed-size inputs throw `ArgumentError` unless exactly 32 bytes (the
reference enforces this by type). Field operations are total over
their domains.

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
