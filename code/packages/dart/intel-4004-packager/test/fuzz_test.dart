/// Fuzz campaign for `coding_adventures_intel4004_packager`,
/// using the in-lane `fuzz` package: hostile bytes become HEX
/// text (or encode inputs), and the model asserts only
/// [Intel4004HexError] ever escapes decoding, verdicts stay
/// deterministic, and accepted images re-encode to equal
/// values. Fixed seed, so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_intel4004_packager/intel4004_packager.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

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

  // Hostile text: hex-shaped runs mixed with colons,
  // whitespace (ASCII and wide), and outright garbage.
  String hostileText() {
    final out = StringBuffer();
    final lines = b() % 5;
    for (var l = 0; l < lines; l++) {
      final pick = b() % 10;
      if (pick < 4) {
        out.write(':');
        final n = b() % 24;
        const alphabet = '0123456789ABCDEFabcdefgGzZ \t:';
        for (var i = 0; i < n; i++) {
          out.write(alphabet[b() % alphabet.length]);
        }
      } else if (pick < 6) {
        const pads = [
          ' ',
          '\t',
          '\r\n',
          '\n',
          '\u00a0', // NBSP: trimmable whitespace.
          '\u2028', // LINE SEPARATOR: trimmable.
          '\ufeff', // ZWNBSP: significant, never trimmed.
        ];
        out.write(pads[b() % pads.length]);
      } else if (pick < 8) {
        out.write(String.fromCharCode(b() % 0x3001));
      } else {
        out.writeCharCode(0xd800 + (b() % 0x400));
      }
      if (b() % 2 == 0) {
        out.write('\n');
      }
    }
    return out.toString();
  }

  try {
    if (b() % 3 == 0) {
      // Encode direction with hostile binaries and origins.
      final length = b() % 40;
      final binary = Uint8List.fromList(
        [for (var i = 0; i < length; i++) b()],
      );
      final origin = [0, 1, 0xffff, 0x12345, 0xffffffff][b() % 5];
      cov.recordEdge(32 + (binary.length % 16));
      String run() {
        try {
          return 'ok:${encodeHex(binary, origin)}';
        } on Intel4004HexError catch (e) {
          return 'err:$e';
        }
      }

      final a = run();
      final c = run();
      if (a != c) {
        return OutcomeCrash('flaky-encode', ['determinism']);
      }
      if (a == 'err:binary must be non-empty') {
        if (binary.isNotEmpty) {
          return OutcomeCrash('spurious-empty', ['model']);
        }
      } else if (!a.startsWith('ok:')) {
        return OutcomeCrash('unexpected-encode-error', ['model']);
      }
      return const OutcomePass();
    }

    final text = hostileText();
    cov.recordEdge(64 + (text.length % 32));
    String run() {
      try {
        final decoded = decodeHex(text);
        return 'ok:${decoded.origin}:${decoded.binary.length}';
      } on Intel4004HexError catch (e) {
        return 'err:$e';
      }
    }

    final a = run();
    cov.recordEdge(a.startsWith('ok:') ? 128 : 129);
    final c = run();
    if (a != c) {
      return OutcomeCrash('flaky-decode', ['determinism']);
    }
    if (a.startsWith('ok:')) {
      // Accepted images re-encode to equal values.
      final decoded = decodeHex(text);
      if (decoded.binary.isEmpty) {
        return const OutcomePass();
      }
      final redecoded = decodeHex(
        encodeHex(decoded.binary, decoded.origin),
      );
      if (redecoded != decoded) {
        return OutcomeCrash('reencode-drift', ['model']);
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(':03000000D5B20175\n:00000001FF\n'.codeUnits),
      Uint8List.fromList(List<int>.filled(20, 0xff)),
      Uint8List.fromList(List<int>.generate(32, (i) => i * 5)),
      Uint8List.fromList(':00000001FF\n'.codeUnits),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 1366); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(1366)),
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
