/// Property tests for `coding_adventures_tls13_inner_plaintext`
/// over the in-lane `pbt` package: a round-trip model and a
/// scan model. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_inner_plaintext/tls13_inner_plaintext.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

void main() {
  group('properties', () {
    test('round trip over types and paddings', () {
      // ((typeIdx, contentLen), (padLen, cap)).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(3)),
          Gen.integer(_b(0), _b(8)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(8)),
          Gen.integer(_b(0), _b(20)),
        ),
      );
      const types = [
        TlsContentType.alert,
        TlsContentType.handshake,
        TlsContentType.applicationData,
        TlsContentType.applicationData,
      ];
      _check(
        'round trip',
        checkProperty<((BigInt, BigInt), (BigInt, BigInt))>(
          _b(17101),
          PbtOptions(numTests: 400, seed: _b(17101)),
          (rng) => gen.sample(rng),
          (t) {
            final type = types[t.$1.$1.toInt() % types.length];
            final contentLength = t.$1.$2.toInt();
            final padLength = t.$2.$1.toInt();
            final cap = t.$2.$2.toInt();
            final policy = Tls13InnerPlaintextPolicy(
              [
                TlsContentType.alert,
                TlsContentType.handshake,
                TlsContentType.applicationData,
              ],
              64,
            );
            final content = Uint8List.fromList(
              List<int>.filled(contentLength, 0x5a),
            );
            final output = Uint8List(cap);

            String encodeOutcome;
            Uint8List? bytes;
            try {
              final length = encodeTls13InnerPlaintext(
                policy,
                type,
                content,
                padLength,
                output,
              );
              encodeOutcome = 'ok';
              bytes = Uint8List.fromList(output.sublist(0, length));
            } on InnerPlaintextError catch (error) {
              encodeOutcome = error.kind.debugName;
            }
            final needed = contentLength + 1 + padLength;
            String expected;
            if (contentLength == 0 && type != TlsContentType.applicationData) {
              expected = 'EmptyControlContent';
            } else if (needed > 64) {
              expected = 'InnerPlaintextTooLong';
            } else if (cap < needed) {
              expected = 'OutputTooSmall';
            } else {
              expected = 'ok';
            }
            if (encodeOutcome != expected) return false;
            if (encodeOutcome != 'ok') return true;
            final decoded = decodeTls13InnerPlaintext(policy, bytes!);
            if (decoded.contentType != type) return false;
            if (decoded.content.join(',') != content.join(',')) return false;
            if (decoded.paddingLength != padLength) return false;
            return true;
          },
        ),
      );
    });

    test('scan model over hostile bytes', () {
      // ((length, typeIdx), (padLen, maxIdx)).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(9)),
          Gen.integer(_b(0), _b(5)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(4)),
          Gen.integer(_b(0), _b(2)),
        ),
      );
      const typeBytes = [21, 22, 23, 20, 19, 0];
      _check(
        'scan model',
        checkProperty<((BigInt, BigInt), (BigInt, BigInt))>(
          _b(17102),
          PbtOptions(numTests: 500, seed: _b(17102)),
          (rng) => gen.sample(rng),
          (t) {
            final contentLength = t.$1.$1.toInt();
            final typeByte = typeBytes[t.$1.$2.toInt() % typeBytes.length];
            final padLength = t.$2.$1.toInt();
            const maximums = [4, 12, 64];
            final maximum = maximums[t.$2.$2.toInt() % maximums.length];
            // Content avoids the type position: interior zeros
            // plus a nonzero head keep the scan honest.
            final content = [
              for (var i = 0; i < contentLength; i++)
                i == 0 ? 0x41 : (i % 3 == 0 ? 0 : 0x42),
            ];
            final bytes = Uint8List.fromList([
              ...content,
              typeByte,
              ...List<int>.filled(padLength, 0),
            ]);
            final policy = Tls13InnerPlaintextPolicy(
              [TlsContentType.handshake, TlsContentType.applicationData],
              maximum,
            );

            String outcome;
            try {
              final decoded = decodeTls13InnerPlaintext(policy, bytes);
              // The scan must find the planted type byte with
              // the planted padding.
              if (decoded.paddingLength != padLength) return false;
              outcome = 'ok';
            } on InnerPlaintextError catch (error) {
              outcome = error.kind.debugName;
            }
            // Independent model in reference order.
            String expected;
            if (bytes.isEmpty) {
              expected = 'EmptyInnerPlaintext';
            } else if (bytes.length > maximum) {
              expected = 'InnerPlaintextTooLong';
            } else {
              // Last nonzero index, or -1.
              var idx = -1;
              for (var i = bytes.length - 1; i >= 0; i--) {
                if (bytes[i] != 0) {
                  idx = i;
                  break;
                }
              }
              if (idx < 0) {
                expected = 'MissingContentType';
              } else {
                final found = bytes[idx];
                if (found == 20) {
                  expected = 'ProtectedChangeCipherSpec';
                } else if (found != 21 && found != 22 && found != 23) {
                  expected = 'UnknownContentType';
                } else if (found != 22 && found != 23) {
                  expected = 'DisallowedContentType';
                } else if (idx == 0 && found != 23) {
                  expected = 'EmptyControlContent';
                } else {
                  expected = 'ok';
                }
              }
            }
            return outcome == expected;
          },
        ),
      );
    });
  });
}
