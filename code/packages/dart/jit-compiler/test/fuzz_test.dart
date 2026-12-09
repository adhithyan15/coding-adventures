/// Fuzz campaign for `coding_adventures_jit_compiler` over
/// the in-lane `fuzz` package: hostile op streams with
/// boundary offsets and assumptions must only fail in the
/// declared channel ([ArgumentError]) and must be
/// deterministic.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_jit_compiler/jit_compiler.dart';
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

BigInt _big(Uint8List input, int Function() b) {
  // Small values, i64/u64 boundaries, and wide hostile magnitudes.
  switch (b() % 8) {
    case 0:
      return BigInt.from(b() % 16);
    case 1:
      return (BigInt.one << 63) + BigInt.from(b() % 3) - BigInt.one;
    case 2:
      return (BigInt.one << 64) - BigInt.from(b() % 3) - BigInt.one;
    case 3:
      return BigInt.one << 64;
    case 4:
      return BigInt.from(-(b() % 4));
    case 5:
      return (BigInt.one << (b() % 130)) + BigInt.from(b());
    case 6:
      return BigInt.one;
    default:
      return BigInt.from((b() << 8) | b());
  }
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
    final mark = j;
    j = 0;
    try {
      final threshold = _big(input, b);
      final JitCompiler jit;
      try {
        jit = JitCompiler(
          JitCompilerConfig(
            target: TargetIsa.values[b() % 3],
            hotThreshold: threshold,
          ),
        );
      } on ArgumentError {
        return 'bad-threshold';
      }
      final out = StringBuffer();
      final ops = b() % 20;
      for (var i = 0; i < ops; i++) {
        cov.recordEdge(32 + (b() % 16));
        final off = _big(input, b);
        try {
          switch (b() % 7) {
            case 0:
              out.write('o${jit.observeExecution(off) ? 1 : 0};');
            case 1:
              out.write('p${jit.profile(off)?.toString() ?? 'n'};');
            case 2:
              final n = b() % 3;
              out.write(
                'i${jit.installShellBlock(off, [
                          for (var k = 0; k < n; k++) _str(input, b, 5)
                        ]).assumptions.length};',
              );
            case 3:
              out.write('h${jit.hasNativeBlock(off) ? 1 : 0};');
            case 4:
              out.write('b${jit.nativeBlock(off)?.toString() ?? 'n'};');
            case 5:
              out.write('d${jit.deoptimize(off)?.bytecodeOffset ?? 'n'};');
            case 6:
              out.write('c${jit.config};');
          }
        } on ArgumentError {
          out.write('reject;');
        }
      }
      out.write(jit.toString());
      return out.toString();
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
    return const OutcomePass();
  } on ArgumentError {
    return const OutcomePass();
  }
}

void main() {
  group('fuzz', () {
    test('hostile op streams stay in declared channels', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([0, 1, 2, 3, 4, 5, 6, 7]),
          Uint8List.fromList(List.filled(12, 0xff)),
          Uint8List.fromList([2, 2, 0, 0, 0, 1, 5, 3]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(19007)),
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
