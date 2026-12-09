/// Fuzz campaign for
/// `coding_adventures_x509_webpki_roots_snapshot`, using the
/// in-lane `fuzz` package: hostile bytes become snapshots
/// with hostile expected counts, and the model asserts only
/// the lane error ever escapes, verdicts stay deterministic,
/// and accepted snapshots re-encode losslessly. Fixed seed,
/// so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_x509_webpki_roots_snapshot/x509_webpki_roots_snapshot.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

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

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var j = 0;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  try {
    // Shapes cluster on valid frames with hostile outliers:
    // sometimes the real magic, sometimes garbage.
    final magic = Uint8List.fromList('webpki-roots-canonical-v1\x00'.codeUnits);
    final out = <int>[];
    if (b() % 2 == 0) {
      out.addAll(magic);
    } else {
      final n = b() % 30;
      for (var i = 0; i < n; i++) {
        out.add(b());
      }
    }
    final tail = b() % 60;
    for (var i = 0; i < tail; i++) {
      final pick = b() % 10;
      if (pick < 6) {
        out.add(b());
      } else if (pick < 8) {
        // Length-word-ish runs.
        out.addAll([0, 0, 0, 0, 0, 0, 0, b() % 9]);
      } else {
        // u64-band probes.
        out.addAll([
          0xff,
          0xff,
          0xff,
          0xff,
          0xff,
          0xff,
          0xff,
          b() % 256,
          0x80,
          0x00,
          0x00,
          0x00,
          0x00,
          0x00,
          0x00,
          0x00,
        ]);
      }
    }
    final encoded = Uint8List.fromList(out);
    cov.recordEdge(32 + (encoded.length % 32));
    final expectedCount = b() % 5;
    final snapshot = TrustAnchorSnapshot.fromBytes(encoded, expectedCount);

    String run() {
      try {
        snapshot.validate();
        return 'ok';
      } on TrustAnchorSnapshotError catch (e) {
        return 'err:${e.kind}:${e.offset}';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-validate', ['determinism']);
    }
    if (a != 'ok') {
      // Parse failures agree between validate and iterate;
      // count mismatches iterate fine with the wrong count.
      final isCountMismatch = a.startsWith(
        'err:${TrustAnchorSnapshotErrorKind.rootCountMismatch}:',
      );
      try {
        final anchors = snapshot.iter().toList();
        if (!isCountMismatch || anchors.length == expectedCount) {
          return OutcomeCrash('iter-accepted-rejected', ['model']);
        }
        return const OutcomePass();
      } on TrustAnchorSnapshotError {
        if (isCountMismatch) {
          return OutcomeCrash('iter-rejected-count-ok', ['model']);
        }
        return const OutcomePass();
      }
    }
    // Accepted snapshots re-encode losslessly under the model.
    final anchors = snapshot.iter().toList();
    if (anchors.length != expectedCount) {
      return OutcomeCrash('count-drift', ['model']);
    }
    final rebuilt = <int>[...magic];
    void u64(int v) {
      for (var i = 7; i >= 0; i--) {
        rebuilt.add((v >> (i * 8)) & 0xff);
      }
    }

    for (final anchor in anchors) {
      u64(anchor.subject.length);
      rebuilt.addAll(anchor.subject);
      u64(anchor.subjectPublicKeyInfo.length);
      rebuilt.addAll(anchor.subjectPublicKeyInfo);
      final nc = anchor.nameConstraints;
      rebuilt.add(nc == null ? 0 : 1);
      if (nc != null) {
        u64(nc.length);
        rebuilt.addAll(nc);
      }
    }
    if (!_equal(Uint8List.fromList(rebuilt), encoded)) {
      return OutcomeCrash('reencode-drift', ['model']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList('not-a-snapshot'.codeUnits),
      Uint8List.fromList(
        'webpki-roots-canonical-v1\x00'.codeUnits,
      ),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1316); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1316)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, well-formed', () {
      final report = runCampaign();
      expect(report.crashes, isEmpty,
          reason: report.crashes
              .map((c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}')
              .join('; '));
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
