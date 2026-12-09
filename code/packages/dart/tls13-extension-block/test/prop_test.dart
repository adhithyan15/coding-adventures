/// Property tests for
/// `coding_adventures_tls13_extension_block`, using the
/// in-lane `pbt` package: round-trips, truncation totality,
/// duplication, and limit validation — all with fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

Uint8List _encode(List<(int, Uint8List)> entries) {
  final out = <int>[0, 0];
  for (final (type, data) in entries) {
    out.addAll([
      (type >> 8) & 0xff,
      type & 0xff,
      (data.length >> 8) & 0xff,
      data.length & 0xff,
      ...data,
    ]);
  }
  final payload = out.length - 2;
  out[0] = (payload >> 8) & 0xff;
  out[1] = payload & 0xff;
  return Uint8List.fromList(out);
}

bool _equal(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// Distinct-typed entries: retries collide away from earlier types.
Gen<List<(int, Uint8List)>> _distinctGen() => Gen((rng) {
      final count = Gen.integer(_b(0), _b(6)).sample(rng).toInt();
      final used = <int>{};
      final entries = <(int, Uint8List)>[];
      for (var i = 0; i < count; i++) {
        var type = Gen.integer(_b(0), _b(0xffff)).sample(rng).toInt();
        while (used.contains(type)) {
          type = (type + 1) & 0xffff;
        }
        used.add(type);
        entries.add((type, Gen.bytes(0, 20).sample(rng)));
      }
      return entries;
    });

void main() {
  group('properties', () {
    test('encoded blocks round-trip exactly', () {
      _check(
        'round-trip',
        checkProperty<List<(int, Uint8List)>>(
          _b(13301),
          PbtOptions(numTests: 400, seed: _b(13301)),
          (rng) => _distinctGen().sample(rng),
          (entries) {
            final encoded = _encode(entries);
            final block = decodeExtensionBlock(
              encoded,
              ExtensionBlockLimits(65535, 64),
            );
            if (block.length != entries.length ||
                block.isEmpty != entries.isEmpty ||
                block.payloadLength != encoded.length - 2) {
              return false;
            }
            for (var i = 0; i < entries.length; i++) {
              final entry = block.entries[i];
              if (entry.extensionType.wireValue != entries[i].$1 ||
                  !_equal(entry.data, entries[i].$2)) {
                return false;
              }
              final found = block.find(
                ExtensionType.fromWireValue(entries[i].$1),
              );
              if (found == null || !_equal(found.data, entries[i].$2)) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('truncation only ever throws the lane error', () {
      final gen = Gen.tuple2(
        _distinctGen(),
        Gen.integer(_b(0), _b(300)),
      );
      _check(
        'truncation totality',
        checkProperty<(List<(int, Uint8List)>, BigInt)>(
          _b(13302),
          PbtOptions(numTests: 400, seed: _b(13302)),
          (rng) => gen.sample(rng),
          (t) {
            final encoded = _encode(t.$1);
            final cut = t.$2.toInt() % (encoded.length + 1);
            final truncated = encoded.sublist(0, cut);
            try {
              decodeExtensionBlock(
                truncated,
                ExtensionBlockLimits(65535, 64),
              );
              // Only the uncut block decodes.
              return cut == encoded.length;
            } on ExtensionBlockError {
              return cut != encoded.length;
            }
          },
        ),
      );
    });

    test('appended duplicates fail closed', () {
      _check(
        'duplication',
        checkProperty<List<(int, Uint8List)>>(
          _b(13303),
          PbtOptions(numTests: 400, seed: _b(13303)),
          (rng) => _distinctGen().sample(rng),
          (entries) {
            if (entries.isEmpty) {
              return true;
            }
            final doubled = [...entries, entries[0]];
            try {
              decodeExtensionBlock(
                _encode(doubled),
                ExtensionBlockLimits(65535, 64),
              );
              return false;
            } on ExtensionBlockError catch (error) {
              return error == ExtensionBlockError.duplicateExtension;
            }
          },
        ),
      );
    });

    test('limits validate exactly the reviewed bounds', () {
      final gen = Gen.tuple2(
        Gen.integer(_b(-2), _b(65537)),
        Gen.integer(_b(-2), _b(66)),
      );
      _check(
        'limit bounds',
        checkProperty<(BigInt, BigInt)>(
          _b(13304),
          PbtOptions(numTests: 400, seed: _b(13304)),
          (rng) => gen.sample(rng),
          (t) {
            final payload = t.$1.toInt();
            final count = t.$2.toInt();
            final valid =
                payload >= 0 && payload <= 65535 && count >= 1 && count <= 64;
            try {
              final limits = ExtensionBlockLimits(payload, count);
              return valid &&
                  limits.maxPayloadLength == payload &&
                  limits.maxExtensions == count;
            } on ExtensionBlockError catch (error) {
              return !valid && error == ExtensionBlockError.invalidLimits;
            }
          },
        ),
      );
    });
  });
}
