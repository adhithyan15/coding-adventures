/// Property tests for `coding_adventures_tls13_transcript`,
/// using the in-lane `pbt` package: the streaming model
/// (segmentation irrelevance vs one-shot oracles) and the
/// limit model. Fixed seeds.
library;

import 'dart:typed_data';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_sha256/coding_adventures_sha256.dart'
    as sha256;
import 'package:coding_adventures_sha384/sha384.dart' as sha384;
import 'package:coding_adventures_tls13_cipher_suite_policy/tls13_cipher_suite_policy.dart';
import 'package:coding_adventures_tls13_transcript/tls13_transcript.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

SelectedCipherSuite _selectedSuite(CipherSuite suite) {
  final entry = CipherSuitePolicyEntry(suite, BigInt.from(1024));
  return CipherSuitePolicy([entry]).select(suite.wireId);
}

bool _bytesEqual(Uint8List a, Uint8List b) {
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

void main() {
  group('properties', () {
    test('streaming model over suites and segmentations', () {
      // (suite, segment count, total length, fill).
      final gen = Gen.tuple2(
        Gen.tuple2(
          Gen.integer(_b(0), _b(2)),
          Gen.integer(_b(1), _b(4)),
        ),
        Gen.tuple2(
          Gen.integer(_b(0), _b(48)),
          Gen.integer(_b(0), _b(255)),
        ),
      );
      const suites = [
        CipherSuite.tlsAes128GcmSha256,
        CipherSuite.tlsAes256GcmSha384,
        CipherSuite.tlsChacha20Poly1305Sha256,
      ];
      _check(
        'streaming',
        checkProperty<((BigInt, BigInt), (BigInt, BigInt))>(
          _b(15601),
          PbtOptions(numTests: 300, seed: _b(15601)),
          (rng) => gen.sample(rng),
          (t) {
            final suite = suites[t.$1.$1.toInt()];
            final segmentCount = t.$1.$2.toInt();
            final totalLength = t.$2.$1.toInt();
            final fill = t.$2.$2.toInt();
            final whole = Uint8List.fromList(
              List<int>.generate(totalLength, (i) => (fill + i) & 0xff),
            );
            Uint8List oracle() => suite.parameters.hkdfHash == HkdfHash.sha256
                ? sha256.sha256(whole)
                : sha384.sha384(whole);
            // Segmented pending updates, then select.
            final pending = PendingTls13Transcript(TranscriptPolicy(1024));
            for (var s = 0; s < segmentCount; s++) {
              final start = (totalLength * s) ~/ segmentCount;
              final end = (totalLength * (s + 1)) ~/ segmentCount;
              pending.update(Uint8List.sublistView(whole, start, end));
            }
            if (pending.observedBytes != totalLength) {
              return false;
            }
            final selected = pending.select(_selectedSuite(suite));
            if (!_bytesEqual(selected.snapshot().asBytes(), oracle())) {
              return false;
            }
            // One-shot equivalent agrees too.
            final direct = PendingTls13Transcript(TranscriptPolicy(1024));
            direct.update(Uint8List.fromList(whole));
            final directSelected = direct.select(_selectedSuite(suite));
            return directSelected.snapshot() == selected.snapshot();
          },
        ),
      );
    });

    test('limit model over hostile ceilings and segments', () {
      // (limit, first length, second length).
      final gen = Gen.tuple3(
        Gen.integer(_b(0), _b(6)),
        Gen.integer(_b(0), _b(6)),
        Gen.integer(_b(0), _b(6)),
      );
      const limits = [0, 1, 2, 3, 4, 16, 64];
      const lengths = [0, 1, 2, 3, 4, 16, 64];
      _check(
        'limits',
        checkProperty<(BigInt, BigInt, BigInt)>(
          _b(15602),
          PbtOptions(numTests: 300, seed: _b(15602)),
          (rng) => gen.sample(rng),
          (t) {
            final limit = limits[t.$1.toInt()];
            final first = lengths[t.$2.toInt()];
            final second = lengths[t.$3.toInt()];
            PendingTls13Transcript pending;
            try {
              pending = PendingTls13Transcript(TranscriptPolicy(limit));
            } on TranscriptError catch (error) {
              return error.kind ==
                      TranscriptErrorKind.transcriptLimitOutOfRange &&
                  limit == 0;
            }
            final firstBytes = Uint8List(first);
            try {
              pending.update(firstBytes);
            } on TranscriptError catch (error) {
              // Nothing was accepted: the counter stays zero and
              // an empty selection matches the empty oracle.
              if (error.kind != TranscriptErrorKind.transcriptLimitExceeded ||
                  pending.observedBytes != 0) {
                return false;
              }
              final selected = pending.select(
                _selectedSuite(CipherSuite.tlsAes128GcmSha256),
              );
              return _bytesEqual(
                selected.snapshot().asBytes(),
                sha256.sha256(Uint8List(0)),
              );
            }
            if (pending.observedBytes != first) {
              return false;
            }
            final secondBytes = Uint8List(second);
            try {
              pending.update(secondBytes);
            } on TranscriptError catch (error) {
              if (error.kind != TranscriptErrorKind.transcriptLimitExceeded ||
                  pending.observedBytes != first) {
                return false;
              }
              // Atomic: the failed update left the hash state at
              // the first segment only.
              final selected = pending.select(
                _selectedSuite(CipherSuite.tlsAes128GcmSha256),
              );
              return _bytesEqual(
                selected.snapshot().asBytes(),
                sha256.sha256(firstBytes),
              );
            }
            return pending.observedBytes == first + second &&
                first + second <= limit;
          },
        ),
      );
    });
  });
}
