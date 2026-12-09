/// Fuzz campaign for `coding_adventures_vcd_writer` over
/// the in-lane `fuzz` package: hostile op streams must only
/// fail in declared channels ([ArgumentError] on the
/// unrepresentable time/width bands) and must be
/// deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_vcd_writer/vcd_writer.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

String _str(Uint8List input, int Function() b, int maxLen) {
  // Printable bytes plus a hostile slice (C0, DEL, C1,
  // NBSP, U+2028, snowman): never unassigned Cn.
  const hostile = [0x00, 0x01, 0x1f, 0x7f, 0x80, 0x9f, 0x22, 0x5c];
  final len = b() % (maxLen + 1);
  final codes = <int>[];
  for (var i = 0; i < len; i++) {
    final v = b();
    if (v < 200) {
      codes.add(0x20 + (v % 0x5f));
    } else if (v < 230) {
      codes.add(hostile[v % hostile.length]);
    } else if (v < 240) {
      codes.add(0xa0);
    } else if (v < 250) {
      codes.add(0x2028);
    } else {
      codes.add(0x2603);
    }
  }
  return String.fromCharCodes(codes);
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

  String run() {
    final jj = j;
    j = 0;
    try {
      final vcd = VcdWriter(_str(input, b, 6));
      final ids = <String>[];
      var ended = false;
      final ops = b() % 24;
      for (var i = 0; i < ops; i++) {
        cov.recordEdge(32 + (b() % 16));
        switch (b() % 10) {
          case 0:
            vcd.openScope(_str(input, b, 8));
          case 1:
            vcd.openScopeKind(_str(input, b, 8), _str(input, b, 8));
          case 2:
            vcd.closeScope();
          case 3:
            const widths = [0, 1, 2, 4, 8, 32, 63, 64, 65, 128, 0xffffffff];
            const kinds = ['wire', 'reg', 'real', ''];
            try {
              ids.add(
                vcd.declare(
                  _str(input, b, 8),
                  b() % 7 == 0
                      ? 0x100000000 + (b() % 3)
                      : widths[b() % widths.length],
                  kinds[b() % kinds.length],
                ),
              );
            } on ArgumentError {
              // Declared channel for unrepresentable widths.
            }
          case 4:
            vcd.endDefinitions();
            ended = true;
          case 5:
            final t = b() % 11 == 0
                ? 9223372036854775807 + (b() % 2) + 1
                : (b() % 40) - (b() % 3 == 0 ? 5 : 0);
            try {
              vcd.time(t);
            } on ArgumentError {
              // Declared channel for unrepresentable times.
            }
          case 6:
            if (ids.isNotEmpty) {
              const vals = [
                0,
                1,
                2,
                3,
                -1,
                -5,
                255,
                0x7fffffff,
                -0x8000000000000000
              ];
              vcd.valueChange(ids[b() % ids.length], vals[b() % vals.length]);
            }
          case 7:
            if (ids.isNotEmpty) {
              vcd.valueChangeAt(b() % 40, ids[b() % ids.length], (b() % 9) - 4);
            }
          case 8:
            if (ended) {
              vcd.dumpInitial({
                for (final id in ids)
                  if (b() % 2 == 0) id: (b() % 7) - 3,
              });
            }
          case 9:
            // Exercise the text() window mid-stream.
            vcd.text();
        }
      }
      // VarDef Debug over hostile strings must not throw.
      final probe = VarDef(
        name: _str(input, b, 8),
        width: b() % 70,
        varId: _str(input, b, 4),
        kind: _str(input, b, 6),
      ).toString();
      return '${vcd.finish()}|$probe';
    } finally {
      j = jj;
    }
  }

  try {
    final a = run();
    final b2 = run();
    if (a != b2) {
      return const OutcomeCrash('nondeterministic', ['run']);
    }
    return const OutcomePass();
  } on ArgumentError {
    // Declared channel (width/time guards above rethrow
    // nothing else, but op-order interleavings funnel here).
    return const OutcomePass();
  }
}

void main() {
  group('fuzz', () {
    test('hostile op streams stay in declared channels', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([0, 1, 2, 3, 4, 5, 6, 7]),
          Uint8List.fromList(List.filled(16, 0xff)),
          Uint8List.fromList([3, 3, 3, 5, 6, 6, 6, 9]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(18507)),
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
