/// Fuzz campaign for `coding_adventures_protobuf` over the
/// in-lane `fuzz` package: hostile byte blobs decoded field by
/// field must only ever fail as [ProtobufError], and must stay
/// deterministic across readers.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_protobuf/protobuf.dart';
import 'package:test/test.dart';

/// Decodes [input] fully: every field debug plus the terminal.
String _outcome(Uint8List input) {
  final reader = Reader(input);
  final out = StringBuffer();
  while (true) {
    try {
      final field = reader.nextField();
      if (field == null) {
        out.writeln('END');
        return out.toString();
      }
      out.writeln(field.debugName);
    } on ProtobufError catch (error) {
      out.writeln('ERR ${error.debugName}');
      return out.toString();
    }
  }
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  final first = _outcome(input);
  cov.recordEdge(first.length % 32);
  if (first != _outcome(input)) {
    return const OutcomeCrash('nondeterministic', ['run']);
  }
  return const OutcomePass();
}

void main() {
  group('fuzz', () {
    test('hostile blobs stay in declared channels and deterministic', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([0, 1, 2, 3, 4, 5]),
          Uint8List.fromList([0x08, 0x96, 0x01, 0x12, 0x07, 0x74, 0x65, 0x73]),
          Uint8List.fromList(List.filled(40, 0xFF)),
          Uint8List.fromList([255, 0, 127, 34, 92, 10, 200, 40]),
        ],
        FuzzOptions(maxIterations: 600, seed: BigInt.from(20407)),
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
