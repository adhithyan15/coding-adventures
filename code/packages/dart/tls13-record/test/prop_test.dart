/// Property tests for `coding_adventures_tls13_record`
/// over the in-lane `pbt` package: a round-trip model and a
/// framing model. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_record/tls13_record.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

void main() {
  group('properties', () {
    test('round trip over types and lengths', () {
      // ((typeIdx, fragLen), (policyMask, cap)).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(3)),
          Gen.integer(_b(0), _b(8)),
        ),
        Gen.tuple2(
          Gen.integer(_b(1), _b(15)),
          Gen.integer(_b(0), _b(16)),
        ),
      );
      const types = TlsContentType.values;
      _check(
        'round trip',
        checkProperty<((BigInt, BigInt), (BigInt, BigInt))>(
          _b(17001),
          PbtOptions(numTests: 400, seed: _b(17001)),
          (rng) => gen.sample(rng),
          (t) {
            final type = types[t.$1.$1.toInt() % types.length];
            final fragLength = t.$1.$2.toInt();
            final mask = t.$2.$1.toInt();
            final cap = t.$2.$2.toInt();
            final allowed = [
              for (var i = 0; i < 4; i++)
                if ((mask >> i) & 1 == 1) types[i],
            ];
            final policy = Tls13PlaintextPolicy(allowed, 64);
            final fragment =
                Uint8List.fromList(List<int>.filled(fragLength, 0x5a));
            final output = Uint8List(cap);

            String encodeOutcome;
            Uint8List? bytes;
            try {
              final length = encodeTls13Plaintext(
                policy,
                type,
                fragment,
                output,
              );
              encodeOutcome = 'ok';
              bytes = Uint8List.fromList(output.sublist(0, length));
            } on RecordError catch (error) {
              encodeOutcome = error.kind.debugName;
            }
            // Independent model.
            String expected;
            if (!allowed.contains(type)) {
              expected = 'DisallowedContentType';
            } else if (fragLength == 0 &&
                type != TlsContentType.applicationData) {
              expected = 'EmptyControlFragment';
            } else if (cap < 5 + fragLength) {
              expected = 'OutputTooSmall';
            } else {
              expected = 'ok';
            }
            if (encodeOutcome != expected) return false;
            if (encodeOutcome != 'ok') return true;
            // Decode round trip under the same policy.
            final record = decodeTls13Plaintext(policy, bytes!);
            if (record.contentType != type) return false;
            if (record.legacyRecordVersion != 0x0303) return false;
            if (record.fragment.join(',') != fragment.join(',')) return false;
            return true;
          },
        ),
      );
    });

    test('framing model over hostile bytes', () {
      // ((typeByte, versionHi), (versionLo, declLen, tailLen, maxIdx)).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(6)),
          Gen.integer(_b(0), _b(2)),
        ),
        Gen.tuple3(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(0), _b(10)),
          Gen.integer(_b(0), _b(3)),
        ),
      );
      const typeBytes = [20, 21, 22, 23, 19, 24, 0];
      const versionBytes = [0x0301, 0x0303, 0xffff];
      _check(
        'framing model',
        checkProperty<((BigInt, BigInt), (BigInt, BigInt, BigInt))>(
          _b(17002),
          PbtOptions(numTests: 500, seed: _b(17002)),
          (rng) => gen.sample(rng),
          (t) {
            final typeByte = typeBytes[t.$1.$1.toInt() % typeBytes.length];
            final version = versionBytes[t.$1.$2.toInt() % versionBytes.length];
            final declared = t.$2.$1.toInt();
            final tailLength = t.$2.$2.toInt();
            final maxIdx = t.$2.$3.toInt();
            const maximums = [3, 8, 64];
            final maximum = maximums[maxIdx % maximums.length];

            final body = <int>[
              typeByte,
              (version >> 8) & 0xff,
              version & 0xff,
              (declared >> 8) & 0xff,
              declared & 0xff,
              ...List<int>.filled(tailLength, 0x5a),
            ];
            // Sometimes truncate the header itself (only one
            // corner, so full type-0 frames still occur).
            final truncate = t.$1.$1.toInt() == 6 && t.$1.$2.toInt() == 2;
            final bytes = Uint8List.fromList(
              truncate ? body.sublist(0, 3) : body,
            );
            final policy = Tls13PlaintextPolicy(
              [TlsContentType.handshake, TlsContentType.applicationData],
              maximum,
            );

            String outcome;
            try {
              decodeTls13Plaintext(policy, bytes);
              outcome = 'ok';
            } on RecordError catch (error) {
              outcome = error.kind.debugName;
            }
            // Independent model in reference order.
            String expected;
            if (bytes.length < 5) {
              expected = 'TruncatedHeader';
            } else {
              final declaredLength = (bytes[3] << 8) | bytes[4];
              if (declaredLength > maximum) {
                expected = 'FragmentTooLong';
              } else if (bytes.length < 5 + declaredLength) {
                expected = 'TruncatedFragment';
              } else if (typeByte < 20 || typeByte > 23) {
                expected = 'UnknownContentType';
              } else if (typeByte != 22 && typeByte != 23) {
                expected = 'DisallowedContentType';
              } else if (declaredLength == 0 && typeByte != 23) {
                expected = 'EmptyControlFragment';
              } else if (bytes.length != 5 + declaredLength) {
                expected = 'TrailingData';
              } else {
                expected = 'ok';
              }
            }
            return outcome == expected;
          },
        ),
      );
    });
  });
}
