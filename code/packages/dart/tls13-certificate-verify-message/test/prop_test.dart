/// Property tests for
/// `coding_adventures_tls13_certificate_verify_message`, using the
/// in-lane `pbt` package: codec round-trips, failure atomicity,
/// error determinism, and redaction — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_certificate_verify_message/tls13_certificate_verify_message.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

void main() {
  group('properties', () {
    test('valid messages round-trip', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(0xFFFF)),
        Gen.list(0, 64, Gen.integer(BigInt.zero, BigInt.from(255))),
      );
      _check(
        'round-trip',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(6501),
          PbtOptions(numTests: 300, seed: BigInt.from(6501)),
          (rng) => gen.sample(rng),
          (t) {
            final alg = t.$1.toInt();
            final sig = Uint8List.fromList([for (final b in t.$2) b.toInt()]);
            final message = CertificateVerifyMessage(alg, sig);
            final output = Uint8List(message.encodedLength);
            final encoded = message.encode(output);
            final back = CertificateVerifyMessage.decode(encoded);
            return back == message &&
                back.algorithmWireId == alg &&
                back.encodedLength == 4 + sig.length;
          },
        ),
      );
    });

    test('short outputs fail atomically', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(0xFFFF)),
        Gen.list(0, 32, Gen.integer(BigInt.zero, BigInt.from(255))),
      );
      _check(
        'atomic',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(6502),
          PbtOptions(numTests: 300, seed: BigInt.from(6502)),
          (rng) => gen.sample(rng),
          (t) {
            final sig = Uint8List.fromList([for (final b in t.$2) b.toInt()]);
            final message = CertificateVerifyMessage(t.$1.toInt(), sig);
            // Every short length leaves the buffer untouched.
            for (var len = 0; len < message.encodedLength; len++) {
              final output = Uint8List.fromList(List.filled(len, 0xa5));
              try {
                message.encode(output);
              } on OutputTooShort {
                for (var i = 0; i < len; i++) {
                  if (output[i] != 0xa5) {
                    return false;
                  }
                }
                continue;
              }
              return false;
            }
            return true;
          },
        ),
      );
    });

    test('decode errors are deterministic', () {
      final gen = Gen.list(0, 12, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'error-determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(6503),
          PbtOptions(numTests: 300, seed: BigInt.from(6503)),
          (rng) => gen.sample(rng),
          (bytes) {
            final body = Uint8List.fromList([for (final b in bytes) b.toInt()]);
            Object? run() {
              try {
                return CertificateVerifyMessage.decode(body);
              } on MessageError catch (e) {
                return e;
              }
            }

            final a = run();
            final b = run();
            if (a is CertificateVerifyMessage &&
                b is CertificateVerifyMessage) {
              // Re-encode must reproduce the body exactly.
              final out = Uint8List(a.encodedLength);
              final enc = a.encode(out);
              if (enc.length != body.length) {
                return false;
              }
              for (var i = 0; i < enc.length; i++) {
                if (enc[i] != body[i]) {
                  return false;
                }
              }
              return true;
            }
            return a == b && a is MessageError;
          },
        ),
      );
    });

    test('diagnostics never leak bytes', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(0xFFFF)),
        Gen.list(1, 16, Gen.integer(BigInt.zero, BigInt.from(255))),
      );
      _check(
        'redacted',
        checkProperty<(BigInt, List<BigInt>)>(
          BigInt.from(6504),
          PbtOptions(numTests: 300, seed: BigInt.from(6504)),
          (rng) => gen.sample(rng),
          (t) {
            final sig = Uint8List.fromList([for (final b in t.$2) b.toInt()]);
            final message = CertificateVerifyMessage(t.$1.toInt(), sig);
            // The rendering is a fixed redacted string: no
            // algorithm bits, no signature bytes, by construction.
            return message.toString() == 'CertificateVerifyMessage { .. }';
          },
        ),
      );
    });
  });
}
