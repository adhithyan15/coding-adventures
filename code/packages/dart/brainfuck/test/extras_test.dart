/// Coverage-closing extras: VM error paths, exact translate texts,
/// grammar accessors, depth-guard pin, and byte-level I/O edges.
library;

import 'dart:convert';

import 'package:coding_adventures_brainfuck/brainfuck.dart';
import 'package:coding_adventures_parser/parser.dart';
import 'package:coding_adventures_virtual_machine/virtual_machine.dart';
import 'package:test/test.dart';

void main() {
  group('translate texts', () {
    test('unmatched close text is exact', () {
      try {
        translate(']');
        fail('expected a FormatException');
      } on FormatException catch (e) {
        expect(
            e.message,
            equals(
                "Unmatched ']' — found a closing bracket without a matching '['"));
      }
    });

    test('unmatched open text counts brackets', () {
      try {
        translate('[[+');
        fail('expected a FormatException');
      } on FormatException catch (e) {
        expect(
            e.message,
            equals(
                "Unmatched '[' — found 2 opening bracket(s) without matching ']'"));
      }
    });

    test('translate carries no constants or names', () {
      final code = translate('++[>+<-].,');
      expect(code.constants, isEmpty);
      expect(code.names, isEmpty);
    });
  });

  group('vm error paths', () {
    test('unknown opcode names itself', () {
      final bfVm = BrainfuckVM('');
      final code = CodeObject(
        instructions: [const Instruction(opcode: 0x09)],
        constants: [],
        names: [],
      );
      try {
        bfVm.execute(code);
        fail('expected an InvalidOpcodeError');
      } on InvalidOpcodeError catch (e) {
        expect(e.message, equals('Unknown Brainfuck opcode: 0x09'));
      }
    });

    test('loop start without target throws', () {
      final bfVm = BrainfuckVM(''); // cell 0: loop skipped unless target read
      final code = CodeObject(
        instructions: [const Instruction(opcode: opLoopStart)],
        constants: [],
        names: [],
      );
      expect(
          () => bfVm.execute(code),
          throwsA(isA<InvalidOperandError>().having((e) => e.message, 'message',
              equals('LOOP_START requires a jump target'))));
    });

    test('loop end without target throws', () {
      final bfVm = BrainfuckVM('');
      bfVm.tape[0] = 1; // nonzero: loop-back path reads the target
      final code = CodeObject(
        instructions: [const Instruction(opcode: opLoopEnd)],
        constants: [],
        names: [],
      );
      expect(
          () => bfVm.execute(code),
          throwsA(isA<InvalidOperandError>().having((e) => e.message, 'message',
              equals('LOOP_END requires a jump target'))));
    });

    test('negative pc is out of bounds', () {
      final bfVm = BrainfuckVM('');
      // A hand-built negative jump target drives pc below zero; the
      // run-loop guard admits it and the step guard rejects it.
      final code = CodeObject(
        instructions: [
          const Instruction(opcode: opLoopStart, operand: IndexOperand(-1)),
        ],
        constants: [],
        names: [],
      );
      expect(
          () => bfVm.execute(code),
          throwsA(isA<InvalidOpcodeError>().having(
              (e) => e.message, 'message', equals('PC -1 out of bounds'))));
    });

    test('trace snapshots carry output only for output', () {
      final bfVm = BrainfuckVM('');
      final traces = bfVm.execute(translate('+.'));
      expect(traces[0].output, isNull);
      expect(traces[1].output, equals(String.fromCharCode(1)));
      expect(traces[0].pc, equals(0));
      expect(traces[1].pc, equals(1));
      expect(traces[2].description, equals('HALT'));
    });

    test('fresh vm state', () {
      final bfVm = BrainfuckVM('hi');
      expect(bfVm.dp, equals(0));
      expect(bfVm.inputPos, equals(0));
      expect(bfVm.inputBuffer, equals([104, 105]));
      expect(bfVm.tape.length, equals(tapeSize));
      expect(bfVm.tape.every((c) => c == 0), isTrue);
      expect(bfVm.vm.pc, equals(0));
      expect(bfVm.vm.halted, isFalse);
    });
  });

  group('byte edges', () {
    test('output of zero cell emits NUL', () {
      final result = executeBrainfuck('.', '');
      expect(result.output, equals('\x00'));
    });

    test('non-ascii input feeds utf8 bytes', () {
      // 'é' is [0xC3, 0xA9] in UTF-8, like the reference's .bytes().
      final result = executeBrainfuck(',>,<.', 'é');
      expect(result.tape[0], equals(0xC3));
      expect(result.tape[1], equals(0xA9));
      expect(result.output, equals(String.fromCharCode(0xC3)));
      expect(utf8.encode(result.output), equals([0xC3, 0x83]));
    });

    test('opcodes and tape size are stable', () {
      expect(opRight, equals(0x01));
      expect(opLeft, equals(0x02));
      expect(opInc, equals(0x03));
      expect(opDec, equals(0x04));
      expect(opOutput, equals(0x05));
      expect(opInput, equals(0x06));
      expect(opLoopStart, equals(0x07));
      expect(opLoopEnd, equals(0x08));
      expect(opHalt, equals(0xFF));
      expect(tapeSize, equals(30000));
    });
  });

  group('front-end accessors', () {
    test('token grammar spec matches the grammar file', () {
      final spec = brainfuckTokenGrammarSpec();
      expect(spec.version, equals(1));
      expect(
          [for (final d in spec.definitions) d.name],
          equals([
            'RIGHT',
            'LEFT',
            'INC',
            'DEC',
            'OUTPUT',
            'INPUT',
            'LOOP_START',
            'LOOP_END',
          ]));
    });

    test('max rule depth is 170', () {
      expect(maxRuleDepth, equals(170));
    });

    test('depth guard trips cleanly', () {
      expect(() => parseBrainfuck('${'[' * 5000}+${']' * 5000}'),
          throwsA(isA<GrammarParseError>()));
    });
  });
}
