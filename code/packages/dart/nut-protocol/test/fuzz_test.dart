/// Fuzz campaign for `coding_adventures_nut_protocol` over
/// the in-lane `fuzz` package: hostile byte blobs must only
/// fail in the declared channel ([NutProtocolError]) and must
/// be deterministic; successes Debug hygienically.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_nut_protocol/nut_protocol.dart';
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

  String run() {
    final mark = j;
    j = 0;
    try {
      // Blob shapes: raw hostile bytes, line soup, or a mutated
      // valid listing.
      final Uint8List blob;
      switch (b() % 3) {
        case 0:
          final len = b() % 160;
          blob = Uint8List.fromList([for (var i = 0; i < len; i++) b()]);
        case 1:
          const pieces = [
            'BEGIN LIST VAR ups\n',
            'VAR ups ',
            'x "v"\n',
            'END LIST VAR ups\n',
            'ERR boom\n',
            'ups',
            '"',
            r'\',
            '\r',
            '\n',
            ' ',
            '\u{a0}',
            '\u{2028}',
            '\u{2603}',
          ];
          final buf = StringBuffer();
          final n = b() % 8;
          for (var i = 0; i < n; i++) {
            buf.write(pieces[b() % pieces.length]);
          }
          blob = Uint8List.fromList(utf8.encode(buf.toString()));
        default:
          final base = Uint8List.fromList(
            utf8.encode(
              'BEGIN LIST VAR ups\nVAR ups x "1"\nEND LIST VAR ups\n',
            ),
          );
          blob = Uint8List.fromList(base);
          final edits = 1 + (b() % 4);
          for (var i = 0; i < edits; i++) {
            blob[b() % blob.length] = b();
          }
      }
      cov.recordEdge(32 + (blob.length % 16));
      try {
        final response = decodeListVarResponse(blob, 'ups');
        final debug = response.toString();
        for (final rune in debug.runes) {
          if (rune < 0x20 || (rune >= 0x7f && rune <= 0x9f)) {
            return 'UNHYGIENIC';
          }
        }
        return 'ok:${response.variables.length}:$debug';
      } on NutProtocolError catch (e) {
        return 'err:${e.debugName}';
      }
    } finally {
      j = mark;
    }
  }

  try {
    final a = run();
    final b2 = run();
    if (a != b2) {
      return const OutcomeCrash('nondeterministic', ['run']);
    }
    if (a == 'UNHYGIENIC') {
      return const OutcomeCrash('unhygienic-debug', ['debug']);
    }
    return const OutcomePass();
  } on NutProtocolError {
    return const OutcomePass();
  }
}

void main() {
  group('fuzz', () {
    test('hostile blobs stay in declared channels', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList(
            utf8.encode('BEGIN LIST VAR ups\nEND LIST VAR ups\n'),
          ),
          Uint8List.fromList([0xff, 0x00, 0x22, 0x5c, 0x0a, 0x0d]),
          Uint8List.fromList(utf8.encode('VAR ups x "1"\n')),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(20107)),
        _target,
      );
      expect(
        report.crashes,
        isEmpty,
        reason: 'crashes: ${report.crashes.map((c) => c.signature).join(',')}',
      );
      expect(report.totalEdges, greaterThan(0));
    });
  });
}
