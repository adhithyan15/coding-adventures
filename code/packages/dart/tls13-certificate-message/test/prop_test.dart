/// Property tests for
/// `coding_adventures_tls13_certificate_message` over the
/// in-lane `pbt` package: a frame model and iterator
/// agreement. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_tls13_certificate_message/tls13_certificate_message.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

int _u24(Uint8List bytes, int offset) =>
    (bytes[offset] << 16) | (bytes[offset + 1] << 8) | bytes[offset + 2];

/// Independent frame model: parse [bytes] with the reference
/// check order and return the expected `(kind tag, offset)`.
/// Entry ceilings are generous, so only framing fires here.
(String, int) _model(Uint8List bytes) {
  if (bytes.isEmpty) return ('Truncated(RequestContext)', 0);
  final contextLength = bytes[0];
  final contextEnd = 1 + contextLength;
  if (bytes.length < contextEnd) {
    return ('Truncated(RequestContext)', bytes.length);
  }
  if (bytes.length < contextEnd + 3) {
    return ('Truncated(CertificateListLength)', contextEnd);
  }
  final listLength = _u24(bytes, contextEnd);
  final listEnd = contextEnd + 3 + listLength;
  if (bytes.length < listEnd) {
    return ('Truncated(CertificateList)', bytes.length);
  }
  if (listEnd != bytes.length) return ('TrailingData', listEnd);
  // Walk the entries with generous ceilings.
  var rest = listEnd - (contextEnd + 3);
  var at = contextEnd + 3;
  while (rest > 0) {
    if (rest < 3) return ('Truncated(CertificateLength)', at);
    final certLength = _u24(bytes, at);
    if (certLength == 0) return ('EmptyCertificate', at);
    if (rest < 3 + certLength) return ('Truncated(Certificate)', at + 3);
    if (rest < 5 + certLength) {
      return ('Truncated(ExtensionsLength)', at + 3 + certLength);
    }
    final extLength =
        (bytes[at + 3 + certLength] << 8) | bytes[at + 4 + certLength];
    if (rest < 5 + certLength + extLength) {
      return ('Truncated(Extensions)', at + 5 + certLength);
    }
    final entryEnd = 5 + certLength + extLength;
    rest -= entryEnd;
    at += entryEnd;
  }
  return ('ok', -1);
}

void main() {
  group('properties', () {
    test('frame model over hostile shapes', () {
      // ((ctxLen, entryCount, certLen), (extLen, drop, extra)).
      final gen = Gen.tuple2(
        Gen.tuple3(
          Gen.integer(_b(0), _b(4)),
          Gen.integer(_b(0), _b(3)),
          Gen.integer(_b(0), _b(6)),
        ),
        Gen.tuple3(
          Gen.integer(_b(0), _b(6)),
          Gen.integer(_b(0), _b(6)),
          Gen.integer(_b(0), _b(2)),
        ),
      );
      _check(
        'frame model',
        checkProperty<((BigInt, BigInt, BigInt), (BigInt, BigInt, BigInt))>(
          _b(16501),
          PbtOptions(numTests: 500, seed: _b(16501)),
          (rng) => gen.sample(rng),
          (t) {
            final ctxLength = t.$1.$1.toInt();
            final entryCount = t.$1.$2.toInt();
            final certLength = t.$1.$3.toInt();
            final extLength = t.$2.$1.toInt();
            final drop = t.$2.$2.toInt();
            final extra = t.$2.$3.toInt();

            final body = <int>[
              ctxLength,
              ...List<int>.filled(ctxLength, 0xaa),
            ];
            final entries = <int>[];
            for (var i = 0; i < entryCount; i++) {
              entries.addAll([
                (certLength >> 16) & 0xff,
                (certLength >> 8) & 0xff,
                certLength & 0xff,
                ...List<int>.filled(certLength, 0x30 + i),
                (extLength >> 8) & 0xff,
                extLength & 0xff,
                ...List<int>.filled(extLength, 0x50 + i),
              ]);
            }
            body.addAll([
              (entries.length >> 16) & 0xff,
              (entries.length >> 8) & 0xff,
              entries.length & 0xff,
              ...entries,
            ]);
            body.addAll(List<int>.filled(extra, 0x99));
            final cut = drop > body.length ? 0 : body.length - drop;
            final bytes = Uint8List.fromList(body.sublist(0, cut));

            final (expectedTag, expectedOffset) = _model(bytes);
            String outcomeTag;
            var outcomeOffset = -1;
            try {
              decodeTls13CertificateMessage(
                bytes,
                const Tls13CertificateMessageLimits(
                  100000,
                  100000,
                  100000,
                  100000,
                  100000,
                  100000,
                ),
              );
              outcomeTag = 'ok';
            } on Tls13CertificateMessageError catch (error) {
              outcomeTag = error.kind.debugName;
              outcomeOffset = error.offset;
            }
            return outcomeTag == expectedTag && outcomeOffset == expectedOffset;
          },
        ),
      );
    });

    test('iterator agrees with construction', () {
      // ((ctxLen, entryCount), seed).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(8)),
          Gen.integer(_b(0), _b(4)),
        ),
        Gen.integer(_b(0), _b(999)),
      );
      _check(
        'iterator agreement',
        checkProperty<((BigInt, BigInt), BigInt)>(
          _b(16502),
          PbtOptions(numTests: 300, seed: _b(16502)),
          (rng) => gen.sample(rng),
          (t) {
            final ctxLength = t.$1.$1.toInt();
            final entryCount = t.$1.$2.toInt();
            var state = t.$2.toInt() + 1;
            int next(int n) {
              state = (state * 1103515245 + 12345) & 0x7fffffff;
              return state % n;
            }

            final certs = [
              for (var i = 0; i < entryCount; i++)
                [
                  for (var k = 0, n = 1 + next(6); k < n; k++) next(256),
                ],
            ];
            final exts = [
              for (var i = 0; i < entryCount; i++)
                [for (var k = 0, n = next(6); k < n; k++) next(256)],
            ];
            final body = <int>[
              ctxLength,
              ...List<int>.filled(ctxLength, 0xaa),
            ];
            final entries = <int>[];
            for (var i = 0; i < entryCount; i++) {
              entries.addAll([
                0,
                0,
                certs[i].length,
                ...certs[i],
                0,
                exts[i].length,
                ...exts[i],
              ]);
            }
            body.addAll([0, 0, entries.length, ...entries]);
            final bytes = Uint8List.fromList(body);
            final decoded = decodeTls13CertificateMessage(
              bytes,
              const Tls13CertificateMessageLimits(
                100000,
                100000,
                100000,
                100000,
                100000,
                100000,
              ),
            );
            if (decoded.certificateCount != entryCount) return false;
            final yielded = decoded.entries.toList();
            if (yielded.length != entryCount) return false;
            for (var i = 0; i < entryCount; i++) {
              if (yielded[i].index != i) return false;
              if (yielded[i].certificateData.join(',') != certs[i].join(',')) {
                return false;
              }
              if (yielded[i].extensions.join(',') != exts[i].join(',')) {
                return false;
              }
              final encodedExt = yielded[i].encodedExtensions;
              if (encodedExt.length != 2 + exts[i].length) return false;
              if (encodedExt[0] != 0 || encodedExt[1] != exts[i].length) {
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
