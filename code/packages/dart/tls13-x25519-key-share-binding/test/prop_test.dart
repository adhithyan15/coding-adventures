/// Property tests for `coding_adventures_tls13_x25519_key_share_binding`
/// over the in-lane `pbt` package: twin determinism with
/// independent-primitive agreement, and the mismatch matrix
/// (robust to the 2^-128 public-key collision either way).
/// Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_key_share/tls13_key_share.dart';
import 'package:coding_adventures_tls13_named_group_policy/tls13_named_group_policy.dart';
import 'package:coding_adventures_tls13_x25519_key_share_binding/tls13_x25519_key_share_binding.dart';
import 'package:coding_adventures_x25519/x25519.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

NamedGroupPolicy _policy() => NamedGroupPolicy(
      [NamedGroup.x25519, NamedGroup.secp256r1],
    );

Uint8List _offer(List<int> publicKey) {
  final bytes = Uint8List(38);
  bytes.setRange(0, 6, [0x00, 0x24, 0x00, 0x1d, 0x00, 0x20]);
  bytes.setRange(6, 38, publicKey);
  return bytes;
}

Uint8List _serverShare(List<int> publicKey) {
  final bytes = Uint8List(36);
  bytes.setRange(0, 4, [0x00, 0x1d, 0x00, 0x20]);
  bytes.setRange(4, 36, publicKey);
  return bytes;
}

DecodedServerKeyShare _server(List<int> offered, List<int> peer) {
  final policy = _policy();
  final offer = decodeClientKeyShares(
    _offer(offered),
    policy,
    KeyShareLimits(2),
  );
  return decodeServerKeyShare(
    _serverShare(peer),
    policy,
    offer,
  );
}

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

void main() {
  group('properties', () {
    test('twin derivations agree with the primitive', () {
      // (peerFill, seed): scalar and peer drawn from the seed stream.
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(255)),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'determinism',
        checkProperty<(BigInt, BigInt)>(
          _b(18001),
          PbtOptions(numTests: 200, seed: _b(18001)),
          (rng) => gen.sample(rng),
          (t) {
            final state = [t.$2.toInt() + 1];
            var scalar = Uint8List.fromList([
              for (var i = 0; i < 32; i++) _next(state) % 256,
            ]);
            // Mix the drawn fill into the scalar for diversity.
            scalar = Uint8List.fromList([
              for (var i = 0; i < 32; i++) scalar[i] ^ (t.$1.toInt() + i),
            ]);
            final peer = Uint8List.fromList([
              for (var i = 0; i < 32; i++) _next(state) % 256,
            ]);
            // A random peer is low-order with probability 2^-250;
            // skip rather than assert if it ever happens.
            final offered = x25519Base(scalar);
            Uint8List expected;
            try {
              expected = x25519(scalar, peer);
            } on X25519LowOrderPoint {
              return true;
            }

            final server = _server(offered, peer);
            final outputA = Uint8List(32);
            final outputB = Uint8List(32);
            final first = deriveBoundX25519SharedSecret(
              server,
              Uint8List.fromList(scalar),
              outputA,
            );
            final second = deriveBoundX25519SharedSecret(
              server,
              Uint8List.fromList(scalar),
              outputB,
            );
            if (first.asBytes.join(',') != expected.join(',')) {
              return false;
            }
            if (second.asBytes.join(',') != expected.join(',')) {
              return false;
            }
            first.dispose();
            second.dispose();
            return outputA.every((byte) => byte == 0) &&
                outputB.every((byte) => byte == 0);
          },
        ),
      );
    });

    test('mismatch matrix follows public-key equality', () {
      // (mode, seed): offer from scalar A, derive with scalar B.
      final gen = Gen.tuple2(
        Gen.integer(_b(0), _b(1)),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'mismatch matrix',
        checkProperty<(BigInt, BigInt)>(
          _b(18002),
          PbtOptions(numTests: 200, seed: _b(18002)),
          (rng) => gen.sample(rng),
          (t) {
            final state = [t.$2.toInt() + 1];
            final scalarA = Uint8List.fromList([
              for (var i = 0; i < 32; i++) _next(state) % 256,
            ]);
            // Mode 1 reuses A (must succeed); mode 0 draws an
            // independent B (must mismatch unless the 2^-128
            // public collision hits, handled either way).
            final scalarB = t.$1.toInt() == 1
                ? Uint8List.fromList(scalarA)
                : Uint8List.fromList([
                    for (var i = 0; i < 32; i++) _next(state) % 256,
                  ]);
            final peer = Uint8List.fromList([
              for (var i = 0; i < 32; i++) _next(state) % 256,
            ]);
            final offered = x25519Base(scalarA);
            final derivedB = x25519Base(scalarB);
            final server = _server(offered, peer);
            final output = Uint8List.fromList(
              List<int>.filled(32, 0xa5),
            );
            final publicsEqual = offered.join(',') == derivedB.join(',');
            try {
              final secret = deriveBoundX25519SharedSecret(
                server,
                scalarB,
                output,
              );
              if (!publicsEqual) return false;
              // A successful derive proves the peer was not
              // low-order, so the oracle call below cannot
              // throw; if it does, the panic falsifies loudly.
              final expected = x25519(scalarB, peer);
              final matches = secret.asBytes.join(',') == expected.join(',');
              secret.dispose();
              return matches;
            } on KeyShareBindingError catch (error) {
              if (publicsEqual) {
                // Equal publics with a binding failure: only a
                // low-order peer explains it.
                return error.kind is KeyAgreementFailure &&
                    output.every((byte) => byte == 0xa5);
              }
              return error.kind == const PrivateScalarDoesNotMatchOffer() &&
                  output.every((byte) => byte == 0xa5);
            }
          },
        ),
      );
    });
  });
}
