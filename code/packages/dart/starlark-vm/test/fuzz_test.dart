/// Hostile-input fuzz campaign: hostile bytes decode (malformed
/// sequences become U+FFFD) and drive the string-taking built-ins plus
/// float display. Only [StarlarkError] and [RangeError] (bad radix) may
/// escape; repeated calls agree. Fixed seed, reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_starlark_vm/starlark_vm.dart';
import 'package:test/test.dart';

String? probe(String text, List<StarlarkValue> extras) {
  final arg = StarlarkString(text);
  final outs = <String>[];
  for (final name in ['int', 'float', 'str', 'len', 'list', 'repr']) {
    try {
      outs.add(callBuiltin(name, [arg]).toDisplayString());
    } on StarlarkError catch (e) {
      outs.add('E$e');
    } on RangeError {
      outs.add('R');
    }
  }
  try {
    outs.add(callBuiltin('int', [arg, StarlarkInt(extras.length % 40 - 2)])
        .toDisplayString());
  } on StarlarkError catch (e) {
    outs.add('E$e');
  } on RangeError {
    outs.add('R');
  }
  for (final v in extras) {
    outs.add(v.toDisplayString());
  }
  return outs.join('\n');
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  final extras = <StarlarkValue>[
    StarlarkInt(input.length),
    StarlarkBool(input.isNotEmpty && input[0] & 1 == 1),
    StarlarkFloat(input.length.toDouble() / 7),
  ];
  String? first;
  for (var round = 0; round < 2; round++) {
    // Unexpected throws escape to the harness as crashes.
    final out = probe(text, extras);
    if (round == 0) {
      first = out;
    } else if (first != out) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
  }
  cov.recordEdge((first!.length % 251) + 64);
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(utf8.encode('42')),
      Uint8List.fromList(utf8.encode('-3.14')),
      Uint8List.fromList(utf8.encode('ff')),
      Uint8List.fromList(utf8.encode('inf')),
      Uint8List.fromList(utf8.encode('nan')),
      Uint8List.fromList(utf8.encode('1e999')),
      Uint8List.fromList(utf8.encode('99999999999999999999999')),
      Uint8List.fromList(utf8.encode('  +0x10  ')),
      Uint8List.fromList([0xED, 0xA0, 0x80]), // CESU-8 surrogate
      Uint8List.fromList([0xFF, 0xFE, 0xFD]),
      Uint8List.fromList(List.filled(64, 0x39)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(41107)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  });
}
