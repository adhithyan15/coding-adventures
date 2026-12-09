/// Property tests for `coding_adventures_x509_extended_key_usage`,
/// using the in-lane `pbt` package: purpose-list round-trips,
/// decoding determinism, offset locality, and redaction — all
/// with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_x509_extended_key_usage/x509_extended_key_usage.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

List<int> _derLength(int length) {
  if (length < 128) {
    return [length];
  }
  final bytes = <int>[];
  var remaining = length;
  while (remaining > 0) {
    bytes.add(remaining & 0xff);
    remaining >>= 8;
  }
  return [0x80 | bytes.length, ...bytes.reversed];
}

List<int> _element(int tag, List<int> value) =>
    [tag, ..._derLength(value.length), ...value];

List<int> _extension(List<int> oidContents, List<int> payload) => _element(
    0x30, [..._element(0x06, oidContents), ..._element(0x04, payload)]);

/// Minimal DER contents for small arcs (all following arcs < 128).
List<int> _oidContents(List<int> arcs) => [
      40 * arcs[0] + arcs[1],
      ...arcs.skip(2),
    ];

Object _tryDecode(Uint8List encoded) {
  try {
    final decoder = Asn1Decoder(Asn1Limits());
    final root = decoder.decodeExact(encoded);
    final generic = decodeX509Extension(decoder, root);
    return decodeExtendedKeyUsage(decoder, generic);
  } on ExtendedKeyUsageError catch (e) {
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
    test('purpose_lists_round_trip_in_wire_order', () {
      final arc = Gen.integer(BigInt.zero, BigInt.from(127));
      final gen = Gen.list(1, 6, arc);
      _check(
        'purpose-map',
        checkProperty<List<BigInt>>(
          BigInt.from(8901),
          PbtOptions(numTests: 300, seed: BigInt.from(8901)),
          (rng) => gen.sample(rng),
          (tail) {
            // Small purpose OIDs: 1.2.3.<tail...> (every arc
            // single-byte encodable).
            final arcs = [
              [1, 2, 3, ...tail.map((b) => b.toInt())],
              [1, 2, 3, 4],
            ];
            final payload = _element(0x30, [
              for (final purpose in arcs)
                ..._element(0x06, _oidContents(purpose)),
            ]);
            final encoded =
                Uint8List.fromList(_extension([0x55, 0x1d, 0x25], payload));
            final result = _tryDecode(encoded);
            if (result is! ExtendedKeyUsage) {
              return false;
            }
            if (result.length != 2 || result.isEmpty) {
              return false;
            }
            for (var index = 0; index < 2; index++) {
              final oid = result.get(index);
              if (oid == null || !oid.equals(arcs[index].map(BigInt.from))) {
                return false;
              }
              if (!result.contains(arcs[index])) {
                return false;
              }
            }
            if (result.contains([9, 9, 9, 9, 9])) {
              return false;
            }
            return result.purposes
                    .map((oid) => oid.arcs.map((a) => a.toInt()).toList())
                    .toList()
                    .toString() ==
                arcs.toString();
          },
        ),
      );
    });

    test('decoding is deterministic', () {
      final gen = Gen.list(0, 24, Gen.integer(BigInt.zero, BigInt.from(255)));
      _check(
        'determinism',
        checkProperty<List<BigInt>>(
          BigInt.from(8902),
          PbtOptions(numTests: 300, seed: BigInt.from(8902)),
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
          BigInt.from(8903),
          PbtOptions(numTests: 300, seed: BigInt.from(8903)),
          (rng) => gen.sample(rng),
          (bytes) {
            final encoded =
                Uint8List.fromList([for (final b in bytes) b.toInt()]);
            final result = _tryDecode(encoded);
            if (result is! ExtendedKeyUsageError) {
              return true;
            }
            // Offsets point at or just past the input (the
            // structure/purpose analogues here are bounded by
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
          BigInt.from(8904),
          PbtOptions(numTests: 300, seed: BigInt.from(8904)),
          (rng) => gen.sample(rng),
          (k) {
            final v = k.toInt();
            // A purpose OID whose last arc varies: failures must
            // name only the kind and offset.
            final payload = _element(0x30, [
              ..._element(0x06, [0x2a, 0x03, v]),
            ]);
            final encoded =
                Uint8List.fromList(_extension([0x55, 0x1d, 0x25], payload));
            final result = _tryDecode(encoded);
            if (result is ExtendedKeyUsage) {
              return true;
            }
            if (result is! ExtendedKeyUsageError) {
              return false;
            }
            final text = result.toString();
            const prefix = 'X.509 extended key usage error ';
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
