/// Coverage-closing extras: context execution, typed stack, value/error
/// semantics, and float display edges.
library;

import 'package:coding_adventures_virtual_machine/virtual_machine.dart';
import 'package:test/test.dart';

void main() {
  group('context execution', () {
    test('context handler receives context', () {
      final vm = GenericVM();
      Object? seen;
      vm.registerContextOpcode(0x01, (vm, instruction, code, context) {
        seen = context;
        // Context handlers advance the PC themselves (no auto-advance,
        // matching the reference): halt so the run terminates.
        vm.halted = true;
        return null;
      });
      final ctx = {'tag': 'ctx'};
      vm.executeWithContext(
          CodeObject(
              instructions: [const Instruction(opcode: 0x01)],
              constants: [],
              names: []),
          ctx);
      expect(identical(seen, ctx), isTrue);
    });

    test('falls back to regular handlers', () {
      final vm = GenericVM();
      var ran = false;
      vm.registerOpcode(0x02, (vm, instruction, code) {
        ran = true;
        return null;
      });
      vm.executeWithContext(
          CodeObject(
              instructions: [const Instruction(opcode: 0x02)],
              constants: [],
              names: []),
          null);
      expect(ran, isTrue);
    });

    test('missing handler throws', () {
      final vm = GenericVM();
      expect(
          () => vm.executeWithContext(
              CodeObject(
                  instructions: [const Instruction(opcode: 0x09)],
                  constants: [],
                  names: []),
              null),
          throwsA(isA<InvalidOpcodeError>()));
    });

    test('frozen rejects context registration', () {
      final vm = GenericVM();
      vm.setFrozen(true);
      expect(
          () => vm.registerContextOpcode(
              0x01, (vm, instruction, code, context) => null),
          throwsA(isA<StateError>().having((e) => e.message, 'message',
              contains('Cannot register context opcodes'))));
    });

    test('unfreeze re-enables registration', () {
      final vm = GenericVM();
      vm.setFrozen(true);
      expect(vm.isFrozen, isTrue);
      vm.setFrozen(false);
      expect(vm.isFrozen, isFalse);
      vm.registerOpcode(Opcodes.halt, (vm, instruction, code) => null);
    });

    test('context handlers advance the pc themselves', () {
      final vm = GenericVM();
      final seen = <int>[];
      vm.registerContextOpcode(0x01, (vm, instruction, code, context) {
        seen.add(vm.pc);
        // No auto-advance on this path: step over both instructions.
        vm.jumpTo(vm.pc + 2);
        return null;
      });
      vm.executeWithContext(
          CodeObject(instructions: [
            const Instruction(opcode: 0x01),
            const Instruction(opcode: 0x01),
          ], constants: [], names: []),
          null);
      // If the loop auto-advanced, the second instruction would run too.
      expect(seen, equals([0]));
    });

    test('halted vm skips execution', () {
      final vm = GenericVM();
      vm.halted = true;
      var ran = false;
      vm.registerContextOpcode(0x01, (vm, instruction, code, context) {
        ran = true;
        return null;
      });
      vm.executeWithContext(
          CodeObject(
              instructions: [const Instruction(opcode: 0x01)],
              constants: [],
              names: []),
          null);
      expect(ran, isFalse);
    });
  });

  group('typed stack', () {
    test('push pop peek round trips', () {
      final vm = GenericVM();
      vm.pushTyped(const TypedVMValue(valueType: 1, value: IntValue(7)));
      expect(vm.peekTyped(),
          equals(const TypedVMValue(valueType: 1, value: IntValue(7))));
      expect(vm.popTyped(),
          equals(const TypedVMValue(valueType: 1, value: IntValue(7))));
    });

    test('empty typed stack throws', () {
      final vm = GenericVM();
      expect(() => vm.popTyped(), throwsA(isA<StackUnderflowError>()));
      expect(() => vm.peekTyped(), throwsA(isA<StackUnderflowError>()));
    });
  });

  group('value semantics', () {
    test('values compare and hash by variant', () {
      final values = <Value>[
        const IntValue(1),
        const IntValue(2),
        const FloatValue(1.0),
        const StrValue('a'),
        const BoolValue(true),
        const BoolValue(false),
        const NullValue(),
      ];
      for (var i = 0; i < values.length; i++) {
        for (var j = 0; j < values.length; j++) {
          expect(values[i] == values[j], equals(i == j));
        }
      }
      final set = <Value>{};
      for (final v in values) {
        set.add(v);
      }
      expect(set.length, equals(values.length));
      expect(const IntValue(1) == 'x', isFalse);
    });

    test('code values compare by code', () {
      final a = CodeObject(instructions: [], constants: [], names: []);
      final b = CodeObject(instructions: [], constants: [], names: []);
      expect(CodeValue(a) == CodeValue(b), isTrue);
      expect(
          CodeValue(a) ==
              CodeValue(CodeObject(
                  instructions: [const Instruction(opcode: Opcodes.halt)],
                  constants: [],
                  names: [])),
          isFalse);
      expect(
          CodeValue(CodeObject(instructions: [], constants: [], names: []))
              .toString(),
          equals('<code>'));
    });

    test('float display edges', () {
      expect(const FloatValue(1.0).toString(), equals('1'));
      expect(const FloatValue(0.1).toString(), equals('0.1'));
      expect(const FloatValue(double.infinity).toString(), equals('inf'));
      expect(
          const FloatValue(double.negativeInfinity).toString(), equals('-inf'));
      expect(const FloatValue(double.nan).toString(), equals('NaN'));
      expect(const FloatValue(-0.0).toString(), equals('-0'));
      expect(
          const FloatValue(1e21).toString(), equals('1000000000000000000000'));
    });

    test('instructions and operands compare', () {
      expect(
          const Instruction(opcode: 1) == const Instruction(opcode: 1), isTrue);
      expect(const Instruction(opcode: 1) == const Instruction(opcode: 2),
          isFalse);
      expect(const IndexOperand(1) == const IndexOperand(2), isFalse);
      expect(const StrOperand('a') == const IndexOperand(1), isFalse);
      expect(const Instruction(opcode: 1) == const IndexOperand(1), isFalse);
    });
  });

  group('coverage closure', () {
    test('hash codes agree with equality', () {
      expect(
          const Instruction(opcode: 1, operand: IndexOperand(2)).hashCode,
          equals(
              const Instruction(opcode: 1, operand: IndexOperand(2)).hashCode));
      expect(const IndexOperand(3).hashCode,
          equals(const IndexOperand(3).hashCode));
      expect(const StrOperand('s').hashCode,
          equals(const StrOperand('s').hashCode));
      CodeObject empty() =>
          CodeObject(instructions: [], constants: [], names: []);
      expect(CodeValue(empty()).hashCode, equals(CodeValue(empty()).hashCode));
      expect(
          const TypedVMValue(valueType: 1, value: IntValue(7)).hashCode,
          equals(
              const TypedVMValue(valueType: 1, value: IntValue(7)).hashCode));
      expect(
          CodeObject(
              instructions: [],
              constants: [const IntValue(1)],
              names: ['x']).hashCode,
          equals(CodeObject(
              instructions: [],
              constants: [const IntValue(1)],
              names: ['x']).hashCode));
    });

    test('tiny floats render in plain notation', () {
      expect(const FloatValue(1e-7).toString(), equals('0.0000001'));
      expect(const FloatValue(-2.5e-7).toString(), equals('-0.00000025'));
      expect(const FloatValue(1e-5).toString(), equals('0.00001'));
    });

    test('code objects compare element-wise', () {
      final a = CodeObject(
          instructions: [const Instruction(opcode: 1)],
          constants: [],
          names: []);
      final same = CodeObject(
          instructions: [const Instruction(opcode: 1)],
          constants: [],
          names: []);
      final different = CodeObject(
          instructions: [const Instruction(opcode: 2)],
          constants: [],
          names: []);
      expect(a == same, isTrue);
      expect(a == different, isFalse);
      final c1 = CodeObject(
          instructions: [], constants: [const IntValue(1)], names: []);
      final c2 = CodeObject(
          instructions: [], constants: [const IntValue(2)], names: []);
      expect(c1 == c2, isFalse);
    });
  });

  group('error semantics', () {
    test('errors compare hash and render', () {
      final errors = <VMError>[
        const StackUnderflowError('a'),
        const UndefinedNameError('b'),
        const DivisionByZeroError('c'),
        const InvalidOpcodeError('d'),
        const InvalidOperandError('e'),
        const VMTypeError('f'),
        const MaxRecursionError('g'),
        const GenericVMError('h'),
      ];
      for (var i = 0; i < errors.length; i++) {
        for (var j = 0; j < errors.length; j++) {
          expect(errors[i] == errors[j], equals(i == j));
        }
      }
      expect(const StackUnderflowError('a') == 'a', isFalse);
      final set = <VMError>{};
      for (final e in errors) {
        set.add(e);
      }
      expect(set.length, equals(errors.length));
      expect(
          const InvalidOpcodeError('o').toString(), equals('InvalidOpcode: o'));
      expect(const InvalidOperandError('p').toString(),
          equals('InvalidOperand: p'));
      expect(const VMTypeError('t').toString(), equals('TypeError: t'));
      expect(
          const MaxRecursionError('m').toString(), equals('MaxRecursion: m'));
      expect(
          const UndefinedNameError('u').toString(), equals('UndefinedName: u'));
    });

    test('negative pc throws in step and context execution', () {
      final stepped = GenericVM()..jumpTo(-1);
      expect(
          () => stepped.step(CodeObject(
              instructions: [const Instruction(opcode: 0x01)],
              constants: [],
              names: [])),
          throwsA(isA<InvalidOpcodeError>()
              .having((e) => e.message, 'message', contains('out of bounds'))));
      final ctx = GenericVM()..jumpTo(-1);
      expect(
          () => ctx.executeWithContext(
              CodeObject(
                  instructions: [const Instruction(opcode: 0x01)],
                  constants: [],
                  names: []),
              null),
          throwsA(isA<InvalidOpcodeError>()
              .having((e) => e.message, 'message', contains('out of bounds'))));
    });

    test('error message contents', () {
      final vm = GenericVM()..setMaxRecursionDepth(1);
      vm.pushFrame({}); // len 0 < max 1: allowed.
      expect(
          () => vm.pushFrame({}),
          throwsA(isA<MaxRecursionError>().having((e) => e.message, 'message',
              contains('Maximum recursion depth of 1 exceeded'))));
      expect(
          () => GenericVM().popFrame(),
          throwsA(isA<GenericVMError>().having((e) => e.message, 'message',
              contains('Cannot pop from empty call stack'))));
      expect(
          () => GenericVM()
              .step(CodeObject(instructions: [], constants: [], names: [])),
          throwsA(isA<InvalidOpcodeError>()
              .having((e) => e.message, 'message', contains('out of bounds'))));
    });
  });
}
