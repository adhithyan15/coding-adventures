/// Fuzz campaign for `coding_adventures_tls13_key_share_entry`,
/// using the in-lane `fuzz` package: hostile bytes frame entry
/// prefixes, and the model asserts decoding only ever throws
/// [KeyShareEntryError], stays deterministic, and re-encodes
/// accepted entries exactly. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_tls13_key_share_entry/tls13_key_share_entry.dart';
import 'package:test/test.dart';

final _limits = KeyShareLimits(64);

Object _run(Uint8List input) {
  try {
    return KeyShareEntry.decodePrefix(input, _limits);
  } on KeyShareEntryError catch (e) {
    return e;
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  cov.recordEdge(40 + input.length % 32);

  try {
    final a = _run(input);
    cov.recordEdge(a is (KeyShareEntry, Uint8List) ? 80 : 81);
    final b = _run(input);
    final same =
        a is (KeyShareEntry, Uint8List) && b is (KeyShareEntry, Uint8List)
            ? a.$1 == b.$1 && a.$2.length == b.$2.length
            : a == b;
    if (!same) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a is (KeyShareEntry, Uint8List)) {
      // Accepted entries re-encode to their exact input prefix,
      // and short outputs fail cleanly.
      final (entry, remainder) = a;
      if (entry.encodedLength + remainder.length != input.length) {
        return OutcomeCrash('bad-split', ['decode']);
      }
      final output = Uint8List(entry.encodedLength);
      final written = entry.encode(output);
      if (written != entry.encodedLength) {
        return OutcomeCrash('bad-length', ['decode']);
      }
      for (var index = 0; index < written; index++) {
        if (output[index] != input[index]) {
          return OutcomeCrash('bad-bytes', ['decode']);
        }
      }
      try {
        entry.encode(Uint8List(entry.encodedLength - 1));
        return OutcomeCrash('short-accepted', ['decode']);
      } on OutputTooSmall {
        // Expected.
      }
    } else if (a is KeyShareEntryError) {
      if (a.toString().isEmpty) {
        return OutcomeCrash('bad-error', ['error']);
      }
    }
    return const OutcomePass();
  } on KeyShareEntryError {
    // Unreachable: _run catches every lane error. Any escape is a
    // real bug.
    return OutcomeCrash('error-escape', ['plumbing']);
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList([0x00, 0x1d, 0x00, 0x02, 0xaa, 0xbb, 0xcc]),
      Uint8List.fromList([0x00, 0x1d, 0x00]),
      Uint8List.fromList([0x00, 0x1d, 0x00, 0x00]),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 702); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(702)),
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
