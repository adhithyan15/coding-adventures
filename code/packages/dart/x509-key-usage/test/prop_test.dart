/// Property tests for `coding_adventures_x509_key_usage`,
/// using the in-lane `pbt` package: mask round-trips,
/// decoding determinism, offset locality, and redaction — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_key_usage/x509_key_usage.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

List<int> _extension(List<int> oidContents, List<int> payload) {
  final oid = [0x06, oidContents.length, ...oidContents];
  final value = [0x04, payload.length, ...payload];
  final body = [...oid, ...value];
  assert(body.length < 128);
  return [0x30, body.length, ...body];
}

/// Minimal DER BIT STRING contents for [mask] (bit zero at bit zero).
List<int> _bitStringFor(int mask) {
  var top = -1;
  for (var bit = 0; bit < 9; bit++) {
    if (mask & (1 << bit) != 0) {
      top = bit;
    }
  }
  final bitLength = top + 1;
  final byteLength = (bitLength + 7) ~/ 8;
  final unused = byteLength * 8 - bitLength;
  final bytes = List<int>.filled(byteLength, 0);
  for (var bit = 0; bit < bitLength; bit++) {
    if (mask & (1 << bit) != 0) {
      bytes[bit ~/ 8] |= 0x80 >> (bit % 8);
    }
  }
  return [0x03, byteLength + 1, unused, ...bytes];
}

Object _tryDecode(Uint8List encoded) {
  try {
    final decoder = Asn1Decoder(Asn1Limits());
    final root = decoder.decodeExact(encoded);
    final generic = decodeX509Extension(decoder, root);
    return decodeKeyUsage(decoder, generic);
  } on KeyUsageError catch (e) {
    return e;
  } on X509ExtensionError catch (e) {
    // Generic-extension failures belong to the dep lane; they must
    // surface unwrapped, never as Structure errors.
    return 'EXTENSION ${e.kind}';
  } on Asn1Exception catch (e) {
    // Outer framing failures belong to the dep lane; they must
    // surface unwrapped, never as Structure errors.
    return 'FRAMING ${e.kind}';
  }
}

void main() {
  group('properties', () {
    test('masks_round_trip_through_minimal_bit_strings', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(0x1ff));
      _check(
        'mask-map',
        checkProperty<BigInt>(
          BigInt.from(8801),
          PbtOptions(numTests: 600, seed: BigInt.from(8801)),
          (rng) => gen.sample(rng),
          (k) {
            final mask = k.toInt();
            final payload = _bitStringFor(mask);
            final encoded =
                Uint8List.fromList(_extension([0x55, 0x1d, 0x0f], payload));
            final result = _tryDecode(encoded);
            if (mask == 0) {
              // A one-bit string with its only bit clear is
              // non-minimal.
              return result is KeyUsageError &&
                  result.kind is NonMinimalNamedBitString;
            }
            if (result is! KeyUsage) {
              return false;
            }
            if (result.bits != mask) {
              return false;
            }
            for (final usage in KeyUsageBit.values) {
              if (result.contains(usage) != (mask & usage.value != 0)) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(8802),
          PbtOptions(numTests: 300, seed: BigInt.from(8802)),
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

    test('error_offsets_stay_local', () {
      final gen = Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'locality',
        checkProperty<List<BigInt>>(
          BigInt.from(8803),
          PbtOptions(numTests: 300, seed: BigInt.from(8803)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final result = _tryDecode(encoded);
            if (result is! KeyUsageError) {
              return true;
            }
            // Offsets point at or just past the input (the
            // structure/bit-string analogues here are bounded by
            // small headers).
            return result.offset >= 0 && result.offset <= encoded.length + 2;
          },
        ),
      );
    });

    test('renderings_leak_no_value_bytes', () {
      final gen = Gen.integer(BigInt.zero, BigInt.from(255));
      _check(
        'redacted',
        checkProperty<BigInt>(
          BigInt.from(8804),
          PbtOptions(numTests: 300, seed: BigInt.from(8804)),
          (rng) => gen.sample(rng),
          (k) {
            final v = k.toInt();
            // A full first byte with one unused bit: the padding
            // bit leaks into the error rendering only as an offset.
            final payload = [0x03, 0x02, 0x01, v];
            final encoded =
                Uint8List.fromList(_extension([0x55, 0x1d, 0x0f], payload));
            final result = _tryDecode(encoded);
            if (result is KeyUsage) {
              return true;
            }
            if (result is! KeyUsageError) {
              return false;
            }
            final text = result.toString();
            const prefix = 'X.509 key usage error ';
            if (!text.startsWith(prefix) || !text.contains('at byte ')) {
              return false;
            }
            // Multi-digit values must not appear verbatim past the
            // fixed prefix (which itself contains '50' via X.509).
            final body = text.substring(prefix.length);
            if (v >= 10 &&
                body.contains(v.toString()) &&
                v.toString() != result.offset.toString()) {
              return false;
            }
            return true;
          },
        ),
      );
    });
  });
}
