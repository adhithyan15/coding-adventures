/// Property tests for
/// `coding_adventures_tls13_supported_versions` over the
/// in-lane `pbt` package: a construction model and a
/// selection round-trip. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_supported_versions/tls13_supported_versions.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

/// Independent construction model: the expected outcome tag
/// for [versions], or 'ok'.
String _model(List<int> versions) {
  if (versions.isEmpty) return 'EmptyOffer';
  if (versions.length > 127) return 'TooManyVersions';
  var containsTls13 = false;
  for (var index = 0; index < versions.length; index++) {
    final version = versions[index];
    if (version < 0 || version > 0xffff) return 'ArgumentError';
    if (version == 0x0304) containsTls13 = true;
    if (versions.sublist(0, index).contains(version)) {
      return 'DuplicateVersion';
    }
  }
  if (!containsTls13) return 'MissingTls13';
  return 'ok';
}

void main() {
  group('properties', () {
    test('construction model over hostile lists', () {
      // ((length, universe, dupAt), (badAt, badKind)).
      final gen = Gen.tuple2(
        Gen.tuple3(
          Gen.integer(_b(0), _b(6)),
          Gen.integer(_b(0), _b(3)),
          Gen.integer(_b(0), _b(6)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(6)),
          Gen.integer(_b(0), _b(3)),
        ),
      );
      const universes = [
        [0x0303, 0x0304, 0x0305],
        [0x0304],
        [0x7a7a, 0x0303],
        [0, 0xffff, 0x0304],
      ];
      _check(
        'construction model',
        checkProperty<((BigInt, BigInt, BigInt), (BigInt, BigInt))>(
          _b(16301),
          PbtOptions(numTests: 500, seed: _b(16301)),
          (rng) => gen.sample(rng),
          (t) {
            var length = t.$1.$1.toInt();
            // Sometimes push past the ceiling.
            if (length == 6) length = 127 + (t.$2.$1.toInt() % 3);
            final universe = universes[t.$1.$2.toInt() % universes.length];
            final versions = [
              for (var i = 0; i < length; i++)
                universe[(i * 2 + 1) % universe.length],
            ];
            // Inject a duplicate.
            final dupAt = t.$1.$3.toInt();
            if (versions.length > 1 && dupAt < versions.length) {
              versions[dupAt] = versions[0];
            }
            // Inject an out-of-range value.
            const badValues = [-1, 0x10000, 1 << 40, -256];
            final badAt = t.$2.$1.toInt();
            if (versions.isNotEmpty && badAt < versions.length) {
              versions[badAt] = badValues[t.$2.$2.toInt() % badValues.length];
            }

            final expected = _model(versions);
            String outcome;
            try {
              ClientVersionOffer(versions);
              outcome = 'ok';
            } on VersionError catch (error) {
              outcome = error.debugName;
            } on ArgumentError {
              outcome = 'ArgumentError';
            }
            return outcome == expected;
          },
        ),
      );
    });

    test('encode and selection round trip on valid offers', () {
      // ((mask, selHi, selLo), selLen).
      final gen = Gen.tuple2(
        Gen.tuple3(
          Gen.integer(_b(1), _b(15)),
          Gen.integer(_b(0), _b(255)),
          Gen.integer(_b(0), _b(255)),
        ),
        Gen.integer(_b(0), _b(3)),
      );
      const universe = [0x0303, 0x0304, 0x0305, 0x7a7a];
      _check(
        'round trip',
        checkProperty<((BigInt, BigInt, BigInt), BigInt)>(
          _b(16302),
          PbtOptions(numTests: 300, seed: _b(16302)),
          (rng) => gen.sample(rng),
          (t) {
            final bits = t.$1.$1.toInt();
            final versions = [
              for (var i = 0; i < 4; i++)
                if ((bits >> i) & 1 == 1) universe[i],
            ];
            ClientVersionOffer? offer;
            try {
              offer = ClientVersionOffer(versions);
            } on VersionError {
              // Offers without TLS 1.3 are invalid here only
              // when the mask omits it.
              return !versions.contains(0x0304);
            }
            final valid = offer;
            // Encode then reframe: the vector parses back.
            final output = Uint8List(valid.encodedLength);
            if (valid.encode(output) != valid.encodedLength) return false;
            if (output[0] != versions.length * 2) return false;
            for (var i = 0; i < versions.length; i++) {
              final framed = (output[1 + 2 * i] << 8) | output[2 + 2 * i];
              if (framed != versions[i]) return false;
            }
            // Selection model.
            final selBytes = [
              t.$1.$2.toInt(),
              t.$1.$3.toInt(),
              t.$1.$2.toInt() ^ t.$1.$3.toInt(),
            ];
            final selLen = t.$2.toInt();
            final data = Uint8List.fromList(selBytes.sublist(0, selLen));
            String expected;
            if (selLen != 2) {
              expected = 'MalformedServerSelection';
            } else {
              final selected = (data[0] << 8) | data[1];
              if (!versions.contains(selected)) {
                expected = 'UnofferedServerSelection';
              } else if (selected < 0x0304) {
                expected = 'ServerSelectedPriorVersion';
              } else if (selected != 0x0304) {
                expected = 'UnsupportedServerSelection';
              } else {
                expected = 'ok';
              }
            }
            String outcome;
            try {
              final selected = valid.validateServerSelection(data);
              outcome = selected.wireId == 0x0304 ? 'ok' : 'wrong-wire';
            } on VersionError catch (error) {
              outcome = error.debugName;
            }
            return outcome == expected;
          },
        ),
      );
    });
  });
}
