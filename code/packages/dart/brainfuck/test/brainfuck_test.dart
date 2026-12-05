/// Port of the reference `brainfuck` unit suite (31 tests).
library;

import 'dart:convert';

import 'package:coding_adventures_brainfuck/brainfuck.dart';
import 'package:coding_adventures_virtual_machine/virtual_machine.dart';
import 'package:test/test.dart';

void expectJumpTarget(CodeObject code, int index, int target) {
  final operand = code.instructions[index].operand;
  if (operand is! IndexOperand || operand.index != target) {
    fail('Expected jump target $target at $index, got $operand');
  }
}

void main() {
  group('translator', () {
    test('translate basic', () {
      final code = translate('+-><.,');
      expect(code.instructions.length, equals(7)); // 6 + HALT
      expect(code.instructions[0].opcode, equals(opInc));
      expect(code.instructions[1].opcode, equals(opDec));
      expect(code.instructions[2].opcode, equals(opRight));
      expect(code.instructions[3].opcode, equals(opLeft));
      expect(code.instructions[4].opcode, equals(opOutput));
      expect(code.instructions[5].opcode, equals(opInput));
      expect(code.instructions[6].opcode, equals(opHalt));
    });

    test('translate ignores comments', () {
      final code = translate('hello + world -');
      expect(code.instructions.length, equals(3)); // +, -, HALT
      expect(code.instructions[0].opcode, equals(opInc));
      expect(code.instructions[1].opcode, equals(opDec));
    });

    test('translate bracket matching', () {
      final code = translate('[+-]');
      expect(code.instructions.length, equals(5)); // [, +, -, ], HALT
      // '[' at 0 jumps past ']' to 4.
      expectJumpTarget(code, 0, 4);
      // ']' at 3 jumps back to 0.
      expectJumpTarget(code, 3, 0);
    });

    test('translate nested brackets', () {
      final code = translate('[[]]');
      expectJumpTarget(code, 0, 4); // outer [ past outer ]
      expectJumpTarget(code, 1, 3); // inner [ past inner ]
      expectJumpTarget(code, 2, 1); // inner ] back to inner [
      expectJumpTarget(code, 3, 0); // outer ] back to outer [
    });

    test('translate unmatched close', () {
      expect(() => translate(']'), throwsFormatException);
      try {
        translate(']');
        fail('expected a FormatException');
      } on FormatException catch (e) {
        expect(e.message, contains("Unmatched ']'"));
      }
    });

    test('translate unmatched open', () {
      expect(() => translate('['), throwsFormatException);
      try {
        translate('[');
        fail('expected a FormatException');
      } on FormatException catch (e) {
        expect(e.message, contains("Unmatched '['"));
      }
    });

    test('translate empty', () {
      final code = translate('');
      expect(code.instructions.length, equals(1)); // Just HALT
      expect(code.instructions[0].opcode, equals(opHalt));
    });
  });

  group('opcodes', () {
    test('op right', () {
      final result = executeBrainfuck('>', '');
      expect(result.dp, equals(1));
    });

    test('op left wraps', () {
      final result = executeBrainfuck('<', '');
      expect(result.dp, equals(tapeSize - 1));
    });

    test('op inc', () {
      final result = executeBrainfuck('+++', '');
      expect(result.tape[0], equals(3));
    });

    test('op dec', () {
      final result = executeBrainfuck('+++-', '');
      expect(result.tape[0], equals(2));
    });

    test('op output', () {
      final result = executeBrainfuck('${'+' * 65}.', '');
      expect(result.output, equals('A'));
    });

    test('op input', () {
      final result = executeBrainfuck(',.', 'X');
      expect(result.output, equals('X'));
      expect(result.tape[0], equals(88)); // b'X'
    });

    test('op input eof', () {
      // Two reads but only one byte available.
      final result = executeBrainfuck(',,', 'A');
      expect(result.tape[0], equals(0)); // second read gets 0 (EOF)
    });
  });

  group('loops', () {
    test('simple loop', () {
      final result = executeBrainfuck('+++[->+<]', '');
      expect(result.tape[0], equals(0));
      expect(result.tape[1], equals(3));
    });

    test('loop skip on zero', () {
      final result = executeBrainfuck('[+++]', '');
      expect(result.tape[0], equals(0)); // body never ran
    });

    test('nested loops', () {
      final result = executeBrainfuck('+++[>++++<-]', '');
      expect(result.tape[0], equals(0));
      expect(result.tape[1], equals(12));
    });
  });

  group('wrapping', () {
    test('inc wraps at 255', () {
      final result = executeBrainfuck('+' * 256, '');
      expect(result.tape[0], equals(0));
    });

    test('dec wraps at zero', () {
      final result = executeBrainfuck('-', '');
      expect(result.tape[0], equals(255));
    });
  });

  group('end to end', () {
    test('empty program', () {
      final result = executeBrainfuck('', '');
      expect(result.output, equals(''));
      expect(result.dp, equals(0));
      expect(result.steps, equals(1)); // just HALT
    });

    test('comments only', () {
      final result = executeBrainfuck('this is all comments', '');
      expect(result.output, equals(''));
      expect(result.steps, equals(1)); // just HALT
    });

    test('addition', () {
      final result = executeBrainfuck('++>+++<[->+<]', '');
      expect(result.tape[0], equals(0));
      expect(result.tape[1], equals(5));
    });

    test('hello world', () {
      const source =
          '++++++++[>++++[>++>+++>+++>+<<<<-]>+>+>->>+[<]<-]>>.>---.+++++++..+++.>>.<-.<.+++.------.--------.>>+.>++.';
      final result = executeBrainfuck(source, '');
      expect(result.output, equals('Hello World!\n'));
    });

    test('input echo', () {
      final result = executeBrainfuck(',.,.,.', 'ABC');
      expect(result.output, equals('ABC'));
    });

    test('cell copy', () {
      final result = executeBrainfuck('+++++[->+>+<<]>[-<+>]', '');
      expect(result.tape[0], equals(5)); // restored
      expect(result.tape[2], equals(5)); // copy
    });

    test('right wraps', () {
      final result = executeBrainfuck('>' * tapeSize, '');
      expect(result.dp, equals(0));
    });
  });

  group('vm direct usage', () {
    test('direct usage', () {
      final code = translate('+++.');
      final bfVm = BrainfuckVM('');
      final traces = bfVm.execute(code);
      // 3 increments + 1 output + 1 halt = 5 traces.
      expect(traces.length, equals(5));
      expect(bfVm.tape[0], equals(3));
      expect(bfVm.vm.output.length, equals(1));
    });

    test('traces contain descriptions', () {
      final code = translate('+>.');
      final bfVm = BrainfuckVM('');
      final traces = bfVm.execute(code);
      expect(traces[0].description, contains('INC'));
      expect(traces[1].description, contains('RIGHT'));
      expect(traces[2].description, contains('OUTPUT'));
    });

    test('execute errors on bad brackets', () {
      expect(() => executeBrainfuck('[', ''), throwsFormatException);
    });
  });

  group('stress', () {
    test('many nested loops', () {
      final result = executeBrainfuck('[[[[[[[]]]]]]]', '');
      expect(result.output, equals(''));
    });

    test('multiple outputs', () {
      final result = executeBrainfuck('+++.>+++++.>+++++++.', '');
      expect(result.output.length, equals(3));
      final bytes = utf8.encode(result.output);
      expect(bytes[0], equals(3));
      expect(bytes[1], equals(5));
      expect(bytes[2], equals(7));
    });
  });
}
