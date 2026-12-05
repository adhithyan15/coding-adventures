/// Hostile-input fuzz campaign for the assembler lane over the
/// in-lane `fuzz` package: arbitrary source text (hostile bytes,
/// unicode spaces, comment markers, bracket soup). Parsing must throw
/// only [AssemblerError]; encoding accepted output must succeed with
/// 32-bit words; everything must be deterministic. Fixed seed.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_assembler/assembler.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:test/test.dart';

String fingerprint(List<ArmInstruction> instructions) {
  final sb = StringBuffer();
  for (final instr in instructions) {
    switch (instr) {
      case DataProcessing(
          :final opcode,
          :final rd,
          :final rn,
          :final operand2,
          :final setFlags
        ):
        final op2 = switch (operand2) {
          RegisterOperand(:final register) => 'R$register',
          ImmediateOperand(:final value) => 'I$value',
        };
        sb.write('D${opcode.value}:$rd:$rn:$op2:${setFlags ? 1 : 0};');
      case Load(:final rd, :final rn):
        sb.write('L$rd:$rn;');
      case Store(:final rd, :final rn):
        sb.write('S$rd:$rn;');
      case Nop():
        sb.write('N;');
      case Label(:final name):
        sb.write('B$name;');
    }
  }
  return sb.toString();
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  // Mix raw hostile bytes with printable soup: half the time decode
  // as (possibly malformed) UTF-8, otherwise map bytes to latin-1 so
  // every byte value survives.
  final asUtf8 = input.isNotEmpty && input[0].isEven;
  final src = asUtf8
      ? utf8.decode(input, allowMalformed: true)
      : String.fromCharCodes(input);
  cov.recordEdge(input.length % 64);
  cov.recordEdge(src.length % 64);

  String? run() {
    try {
      final asm = Assembler();
      final instructions = asm.parse(src);
      cov.recordEdge(instructions.length % 32);
      final words = asm.encode(instructions);
      for (final w in words) {
        if (w < 0 || w > 0xFFFFFFFF) return 'RANGE!';
      }
      cov.recordEdge(words.length % 32);
      return '${fingerprint(instructions)}|${words.join(',')}';
    } on AssemblerError catch (e) {
      // Fail-closed engine errors carry hostile slices safely.
      cov.recordEdge(e.toString().length % 32);
      return null;
    }
  }

  try {
    final a = run();
    final b = run();
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    if (a == 'RANGE!') {
      return const OutcomeCrash('word-range', ['encode']);
    }
    return const OutcomePass();
  } catch (_) {
    // Only AssemblerError may escape parse (caught above); anything
    // else is a fail-closed violation.
    return const OutcomeCrash('unexpected-throw', ['asm']);
  }
}

void main() {
  test('fuzz hostile sources fail closed and stay consistent', () {
    final corpus = <Uint8List>[
      Uint8List.fromList('MOV R0, #1\nADD R2, R0, R1'.codeUnits),
      Uint8List.fromList('LDR R0, [[R1]] ; x // y'.codeUnits),
      Uint8List.fromList([255, 0, 13, 10, 59, 47, 47]),
      Uint8List.fromList('loop:\nNOP\nMOVS SP, #0xFF'.codeUnits),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(
          maxIterations: 3000, seed: BigInt.from(1414), maxInputLen: 128),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(3000));
  });
}
