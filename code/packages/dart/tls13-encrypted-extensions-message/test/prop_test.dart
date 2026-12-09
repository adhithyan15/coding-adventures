/// Property tests for
/// `coding_adventures_tls13_encrypted_extensions_message`,
/// using the in-lane `pbt` package: body identity,
/// round-trips, and rendering redaction — all with fixed
/// seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_encrypted_extensions_message/tls13_encrypted_extensions_message.dart';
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
    test('decoded bodies are identical to the input', () {
      _check(
        'body identity',
        checkProperty<List<(int, Uint8List)>>(
          _b(13401),
          PbtOptions(numTests: 400, seed: _b(13401)),
          (rng) => _distinctGen().sample(rng),
          (entries) {
            final encoded = _encode(entries);
            final message = decodeEncryptedExtensionsMessage(
              encoded,
              ExtensionBlockLimits(65535, 64),
            );
            if (!identical(message.body, encoded)) {
              return false;
            }
            if (message.extensions.length != entries.length) {
              return false;
            }
            for (var i = 0; i < entries.length; i++) {
              final entry = message.extensions.entries[i];
              if (entry.extensionType.wireValue != entries[i].$1 ||
                  entry.data.length != entries[i].$2.length) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('renderings depend only on shape, never payload bytes', () {
      _check(
        'rendering redaction',
        checkProperty<List<(int, Uint8List)>>(
          _b(13402),
          PbtOptions(numTests: 400, seed: _b(13402)),
          (rng) => _distinctGen().sample(rng),
          (entries) {
            Uint8List encodeWith(int Function(int) byteOf) {
              final out = <int>[0, 0];
              for (final (type, data) in entries) {
                out.addAll([
                  (type >> 8) & 0xff,
                  type & 0xff,
                  (data.length >> 8) & 0xff,
                  data.length & 0xff,
                  for (var i = 0; i < data.length; i++) byteOf(i),
                ]);
              }
              final payload = out.length - 2;
              out[0] = (payload >> 8) & 0xff;
              out[1] = payload & 0xff;
              return Uint8List.fromList(out);
            }

            final limits = ExtensionBlockLimits(65535, 64);
            // Same shape, three different payload fills.
            final renderings = [
              for (final fill in [
                (int i) => 0x00,
                (int i) => 0xff,
                (int i) => (i * 37 + 11) & 0xff,
              ])
                '${decodeEncryptedExtensionsMessage(encodeWith(fill), limits)}',
            ];
            return renderings[0] == renderings[1] &&
                renderings[1] == renderings[2];
          },
        ),
      );
    });
  });
}
