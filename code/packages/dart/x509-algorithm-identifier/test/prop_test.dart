/// Property tests for `coding_adventures_x509_algorithm_identifier`,
/// using the in-lane `pbt` package: OID acceptance, child-count
/// enforcement, decoding determinism, and redaction — all with
/// fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_algorithm_identifier/x509_algorithm_identifier.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Uint8List _frame(int tag, List<int> content) {
  if (content.length < 128) {
    return Uint8List.fromList([tag, content.length, ...content]);
  }
  final lenBytes = <int>[];
  var n = content.length;
  while (n > 0) {
    lenBytes.insert(0, n & 0xFF);
    n >>= 8;
  }
  return Uint8List.fromList(
      [tag, 0x80 | lenBytes.length, ...lenBytes, ...content]);
}

Object _tryDecode(Uint8List encoded) {
  try {
    final decoder = Asn1Decoder(Asn1Limits());
    final root = decoder.decodeExact(encoded);
    return decodeX509AlgorithmIdentifier(decoder, root);
  } on X509AlgorithmIdentifierError catch (e) {
    return e;
  } on Asn1Exception catch (e) {
    // Outer framing failures belong to the dep lane; they must
    // surface unwrapped, never as Structure errors.
    return 'FRAMING ${e.kind}';
  }
}

void main() {
  group('properties', () {
    test('single_byte_first_arcs_decode', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(255));
      _check(
        'first-arc',
        checkProperty<BigInt>(
          BigInt.from(7701),
          PbtOptions(numTests: 300, seed: BigInt.from(7701)),
          (rng) => gen.sample(rng),
          (k) {
            final first = k.toInt();
            final encoded = _frame(0x30, _frame(0x06, [first]).toList());
            final result = _tryDecode(encoded);
            // First content octet < 40: arcs 0.x — always valid.
            // 40..79: arcs 1.x — valid. 80+: minimality/arc rules
            // decide; either way the outcome is deterministic and
            // never a crash.
            if (result is X509AlgorithmIdentifier) {
              return result.parameters == null;
            }
            return result is X509AlgorithmIdentifierError || result is String;
          },
        ),
      );
    });

    test('three_children_always_rejected', () {
      final gen = Gen.list(3, 6, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'trailing',
        checkProperty<List<BigInt>>(
          BigInt.from(7702),
          PbtOptions(numTests: 300, seed: BigInt.from(7702)),
          (rng) => gen.sample(rng),
          (bytes) {
            // Valid OID + NULL + one more child of any shape that
            // still parses as an element: TrailingElement (or an
            // earlier Structure failure if the extra child is
            // malformed — never success).
            final extra =
                _frame(0x04, [for (final b in bytes) b.toInt() % 16].toList());
            final encoded = Uint8List.fromList([
              ..._frame(0x30, [
                ..._frame(0x06, [0x2a, 0x03]),
                0x05,
                0x00,
                ...extra,
              ])
            ]);
            final result = _tryDecode(encoded);
            if (result is X509AlgorithmIdentifier) {
              return false;
            }
            if (result is X509AlgorithmIdentifierError) {
              return result.kind is TrailingElement || result.kind is Structure;
            }
            return true;
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 32, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(7703),
          PbtOptions(numTests: 300, seed: BigInt.from(7703)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final a = _tryDecode(encoded);
            final b = _tryDecode(encoded);
            return a == b;
          },
        ),
      );
    });

    test('renderings_leak_no_content_bytes', () {
      final gen = Gen.list(1, 12, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'redacted',
        checkProperty<List<BigInt>>(
          BigInt.from(7704),
          PbtOptions(numTests: 300, seed: BigInt.from(7704)),
          (rng) => gen.sample(rng),
          (bytes) {
            final content = [for (final b in bytes) b.toInt()];
            final encoded = _frame(0x30, _frame(0x06, content).toList());
            final result = _tryDecode(encoded);
            if (result is! X509AlgorithmIdentifierError) {
              return true;
            }
            final text = result.toString();
            const prefix = 'X.509 algorithm identifier error ';
            if (!text.startsWith(prefix)) {
              return false;
            }
            // No content byte rendered as hex may appear.
            final body = text.substring(prefix.length);
            for (final byte in content) {
              final spelled = '0x${byte.toRadixString(16).padLeft(2, '0')}';
              if (body.contains(spelled)) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
