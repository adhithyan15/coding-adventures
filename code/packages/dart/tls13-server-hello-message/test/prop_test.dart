/// Property tests for
/// `coding_adventures_tls13_server_hello_message` over the
/// in-lane `pbt` package: an independent frame model and
/// sentinel classification. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_server_hello_message/tls13_server_hello_message.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

int _u16(Uint8List bytes, int offset) =>
    (bytes[offset] << 8) | bytes[offset + 1];

/// Independent frame model: parse [bytes] with the reference
/// check order and return the expected `(kind tag, offset)`.
/// The extension region holds only well-formed empty entries
/// with distinct types, so entry framing always decodes.
(String, int) _model(Uint8List bytes, int maxMessage) {
  if (bytes.length > maxMessage) return ('MessageTooLong', 0);
  if (bytes.length < 2) return ('Truncated(LegacyVersion)', 0);
  if (_u16(bytes, 0) != 0x0303) return ('InvalidLegacyVersion', 0);
  if (bytes.length < 34) return ('Truncated(Random)', 2);
  if (bytes.length < 35) return ('Truncated(SessionIdEchoLength)', 34);
  final sidLength = bytes[34];
  if (sidLength > 32) return ('SessionIdEchoTooLong', 34);
  final sidEnd = 35 + sidLength;
  if (bytes.length < sidEnd) return ('Truncated(SessionIdEcho)', 35);
  if (bytes.length < sidEnd + 2) return ('Truncated(CipherSuite)', sidEnd);
  if (bytes.length < sidEnd + 3) {
    return ('Truncated(LegacyCompressionMethod)', sidEnd + 2);
  }
  if (bytes[sidEnd + 2] != 0) {
    return ('InvalidLegacyCompressionMethod', sidEnd + 2);
  }
  final extStart = sidEnd + 3;
  // Only two dependency failures are reachable here: the
  // entries are well-formed with distinct types, so a short
  // slice misses the length and any other disagreement is a
  // length mismatch.
  if (bytes.length < extStart + 2) {
    return ('InvalidExtensions(MissingBlockLength)', extStart);
  }
  final extLength = _u16(bytes, extStart);
  if (bytes.length != extStart + 2 + extLength) {
    return ('InvalidExtensions(BlockLengthMismatch)', extStart);
  }
  if (extLength < 6) return ('ExtensionsTooShort', extStart);
  return ('ok', -1);
}

void main() {
  group('properties', () {
    test('frame model over hostile shapes', () {
      // ((version, drop, sidLen), (maxMsg, comp, extIdx)).
      final gen = Gen.tuple2(
        Gen.tuple3(
          Gen.integer(_b(0), _b(5)),
          Gen.integer(_b(0), _b(6)),
          Gen.integer(_b(0), _b(40)),
        ),
        Gen.tuple3(
          Gen.integer(_b(0), _b(3)),
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(0), _b(3)),
        ),
      );
      _check(
        'frame model',
        checkProperty<((BigInt, BigInt, BigInt), (BigInt, BigInt, BigInt))>(
          _b(16101),
          PbtOptions(numTests: 500, seed: _b(16101)),
          (rng) => gen.sample(rng),
          (t) {
            const versions = [0x0303, 0x0301, 0x0304, 0x0000, 0xfefe, 0x0303];
            final version = versions[t.$1.$1.toInt()];
            final drop = t.$1.$2.toInt();
            final sidLength = t.$1.$3.toInt();
            const maxMsgs = [46, 60, 128, 65607];
            final maxMessage = maxMsgs[t.$2.$1.toInt()];
            final compression = t.$2.$2.toInt();
            const extPayloads = [0, 4, 8, 12];
            final extPayload = extPayloads[t.$2.$3.toInt()];

            final body = <int>[
              (version >> 8) & 0xff,
              version & 0xff,
              ...List<int>.filled(32, 0x5a),
              sidLength,
              ...List<int>.filled(sidLength, 0xaa),
              0x13,
              0x01,
              compression,
            ];
            body.addAll([(extPayload >> 8) & 0xff, extPayload & 0xff]);
            for (var i = 0; i < extPayload ~/ 4; i++) {
              body.addAll([0, i, 0, 0]);
            }
            final bytes = Uint8List.fromList(
              body.sublist(0, body.length - drop),
            );

            final (expectedTag, expectedOffset) = _model(bytes, maxMessage);
            String outcomeTag;
            var outcomeOffset = -1;
            try {
              decodeTls13ServerHello(
                bytes,
                Tls13ServerHelloLimits(maxMessage, 0xffff, 64),
              );
              outcomeTag = 'ok';
            } on Tls13ServerHelloError catch (error) {
              outcomeTag = error.kind.debugName;
              outcomeOffset = error.offset;
            }
            return outcomeTag == expectedTag && outcomeOffset == expectedOffset;
          },
        ),
      );
    });

    test('classification matches byte equality with the sentinel', () {
      // ((seed, flip), (sidLen, suite)).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(999)),
          Gen.integer(_b(0), _b(32)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(4)),
          Gen.integer(_b(0), _b(0xffff)),
        ),
      );
      _check(
        'sentinel classification',
        checkProperty<((BigInt, BigInt), (BigInt, BigInt))>(
          _b(16102),
          PbtOptions(numTests: 300, seed: _b(16102)),
          (rng) => gen.sample(rng),
          (t) {
            var state = t.$1.$1.toInt() + 1;
            int next() {
              state = (state * 1103515245 + 12345) & 0x7fffffff;
              return state;
            }

            // Start from the sentinel, then mutate: the flip
            // position decides whether equality survives.
            final random = List<int>.of(tls13HelloRetryRequestRandom);
            final flip = t.$1.$2.toInt();
            var expectRetry = true;
            if (flip < 32) {
              random[flip] = (random[flip] + 1 + next() % 255) % 256;
              expectRetry = random[flip] == tls13HelloRetryRequestRandom[flip];
            }
            // Occasionally start from noise instead.
            if (next() % 3 == 0) {
              for (var i = 0; i < 32; i++) {
                random[i] = next() % 256;
              }
              expectRetry =
                  random.join(',') == tls13HelloRetryRequestRandom.join(',');
            }
            final sidLength = t.$2.$1.toInt();
            final suite = t.$2.$2.toInt();
            final bytes = Uint8List.fromList([
              0x03,
              0x03,
              ...random,
              sidLength,
              ...List<int>.filled(sidLength, 0x22),
              (suite >> 8) & 0xff,
              suite & 0xff,
              0,
              0,
              8,
              0,
              43,
              0,
              4,
              0x03,
              0x04,
              0x03,
              0x03,
            ]);
            final decoded = decodeTls13ServerHello(
              bytes,
              Tls13ServerHelloLimits(128, 0xffff, 64),
            );
            final isRetry =
                decoded.kind == Tls13ServerHelloKind.helloRetryRequest;
            if (isRetry != expectRetry) return false;
            if (decoded.cipherSuite.wireValue != suite) return false;
            return true;
          },
        ),
      );
    });
  });
}
