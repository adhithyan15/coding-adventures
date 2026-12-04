/// Hostile-input fuzz campaign: hostile bytes decode (malformed
/// sequences become U+FFFD) and drive `fromStatesToml`. Only
/// [StateMachineMarkupError] may escape; repeated calls agree. Fixed
/// seed, reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_state_machine_markup_deserializer/state_machine_markup_deserializer.dart';
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  String? first;
  for (var round = 0; round < 2; round++) {
    String? out;
    try {
      final definition = fromStatesToml(text);
      out =
          '${definition.kind.asString}:${definition.states.length}:${definition.transitions.length}';
    } on StateMachineMarkupError catch (e) {
      out = 'E${e.runtimeType}';
    }
    // Unexpected throws escape to the harness as crashes.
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
      Uint8List.fromList(utf8.encode('format = "state-machine/v1"')),
      Uint8List.fromList(utf8.encode('[[states]]\nid = "q0"\ninitial = true')),
      Uint8List.fromList(utf8.encode('alphabet = ["a", "b",]')),
      Uint8List.fromList(utf8.encode('matcher = { literal = "x" }')),
      Uint8List.fromList(utf8.encode('"unterminated')),
      Uint8List.fromList(utf8.encode('on = "a#b" # comment')),
      Uint8List.fromList(utf8.encode(r'name = "a\qb"')),
      Uint8List.fromList(utf8.encode('a = "\\u00e9"')),
      Uint8List.fromList([0xED, 0xA0, 0x80]),
      Uint8List.fromList([0xFF, 0xFE, 0xFD]),
      Uint8List.fromList(List.filled(300, 0x5b)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(53107)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  });
}
