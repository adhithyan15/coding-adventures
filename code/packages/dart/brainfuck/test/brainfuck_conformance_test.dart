import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_brainfuck/brainfuck.dart';
import 'package:test/test.dart';

const int _maxCorpusBytes = 1048576;
const int _readChunkBytes = 16384;
const String _corpusPath =
    '../../../specs/fixtures/brainfuck-interpreter-v1/cases.json';

Map<String, Object?> _loadCorpus(String path) {
  final raf = File(path).openSync();
  try {
    final builder = BytesBuilder(copy: false);
    var total = 0;
    while (true) {
      final chunk = raf.readSync(_readChunkBytes);
      if (chunk.isEmpty) break;
      total += chunk.length;
      if (total > _maxCorpusBytes) {
        throw StateError('Corpus exceeded bounded read limit.');
      }
      builder.add(chunk);
    }
    return jsonDecode(utf8.decode(builder.toBytes())) as Map<String, Object?>;
  } finally {
    raf.closeSync();
  }
}

String _expandSource(List<Object?> pieces) {
  final sb = StringBuffer();
  for (final piece in pieces) {
    if (piece is String) {
      sb.write(piece);
    } else if (piece is List<Object?>) {
      final s = piece[0]! as String;
      final count = piece[1]! as int;
      sb.write(s * count);
    } else {
      throw StateError('Invalid source piece.');
    }
  }
  return sb.toString();
}

Uint8List _hexToBytes(String hex) {
  if (hex.isEmpty) return Uint8List(0);
  final out = Uint8List(hex.length ~/ 2);
  for (var i = 0; i < out.length; i += 1) {
    out[i] = int.parse(hex.substring(i * 2, i * 2 + 2), radix: 16);
  }
  return out;
}

String _bytesToHex(Uint8List bytes) {
  final sb = StringBuffer();
  for (final b in bytes) {
    sb.write(b.toRadixString(16).padLeft(2, '0'));
  }
  return sb.toString();
}

void main() {
  final corpus = _loadCorpus(_corpusPath);
  final cases = (corpus['cases']! as List<Object?>)
      .map((entry) => entry! as Map<String, Object?>)
      .toList();

  test('brainfuck-interpreter-v1 corpus contains at least 45 vectors', () {
    expect(corpus['version'], equals(1));
    expect(cases.length, greaterThanOrEqualTo(45));
  });

  for (final vector in cases) {
    final id = vector['id']! as String;
    final source = _expandSource(vector['source']! as List<Object?>);
    final stdinBytes = _hexToBytes(vector['stdin_hex']! as String);
    final maxSteps = vector['max_steps'] as int? ?? defaultMaxSteps;
    final maxOutputBytes =
        vector['max_output_bytes'] as int? ?? defaultMaxOutputBytes;
    final expected = vector['expect']! as Map<String, Object?>;
    final ending = expected['ending']! as String;

    test('conformance[$id]', () {
      switch (ending) {
        case 'returned':
          final result = BrainfuckInterpreter.run(
            source,
            input: stdinBytes,
            maxSteps: maxSteps,
            maxOutputBytes: maxOutputBytes,
          );
          expect(
            _bytesToHex(result.stdoutBytes),
            equals(expected['stdout_hex']),
          );
          break;
        case 'trapped':
          final trap = expected['trap']! as String;
          final expectedHex = expected['stdout_hex']! as String;
          try {
            BrainfuckInterpreter.run(
              source,
              input: stdinBytes,
              maxSteps: maxSteps,
              maxOutputBytes: maxOutputBytes,
            );
            fail('Expected trap $trap');
          } on TapeBoundsError catch (err) {
            expect(trap, equals('Trap.Bounds'));
            expect(_bytesToHex(err.partialStdout), equals(expectedHex));
          } on StepLimitExceededError catch (err) {
            expect(trap, equals('stepLimit'));
            expect(_bytesToHex(err.partialStdout), equals(expectedHex));
          } on OutputLimitExceededError catch (err) {
            expect(trap, equals('outputLimit'));
            expect(_bytesToHex(err.partialStdout), equals(expectedHex));
          }
          break;
        case 'refused':
          final reason = expected['reason']! as String;
          try {
            BrainfuckInterpreter.run(
              source,
              input: stdinBytes,
              maxSteps: maxSteps,
              maxOutputBytes: maxOutputBytes,
            );
            fail('Expected refusal $reason');
          } on NestingLimitError {
            expect(reason, equals('nesting-limit'));
          } on UnmatchedBracketError catch (err) {
            expect(reason, equals('unmatched-bracket'));
            expect(err.line, equals(expected['line']));
            expect(err.column, equals(expected['column']));
          } on InvalidBudgetError {
            expect(reason, equals('invalid-budget'));
          }
          break;
        default:
          fail('Unknown ending: $ending');
      }
    });
  }
}
