/// Unit tests for the virtual-machine lane, mirroring the reference
/// suite test-for-test (27 tests) with its handler messages.
library;

import 'package:coding_adventures_virtual_machine/virtual_machine.dart';
import 'package:test/test.dart';

String? loadConstHandler(
    GenericVM vm, Instruction instruction, CodeObject code) {
  final operand = instruction.operand;
  if (operand is! IndexOperand) {
    throw const InvalidOperandError('LOAD_CONST requires an Index operand');
  }
  final idx = operand.index;
  if (idx < 0 || idx >= code.constants.length) {
    throw InvalidOperandError('Constant index $idx out of bounds');
  }
  final val = code.constants[idx];
  vm.push(val);
  return 'Loaded constant $val';
}

String? storeNameHandler(
    GenericVM vm, Instruction instruction, CodeObject code) {
  final operand = instruction.operand;
  if (operand is! IndexOperand) {
    throw const InvalidOperandError('STORE_NAME requires an Index operand');
  }
  final idx = operand.index;
  if (idx < 0 || idx >= code.names.length) {
    throw InvalidOperandError('Name index $idx out of bounds');
  }
  final name = code.names[idx];
  final val = vm.pop();
  vm.variables[name] = val;
  return "Stored into '$name'";
}

String? loadNameHandler(
    GenericVM vm, Instruction instruction, CodeObject code) {
  final operand = instruction.operand;
  if (operand is! IndexOperand) {
    throw const InvalidOperandError('LOAD_NAME requires an Index operand');
  }
  final idx = operand.index;
  if (idx < 0 || idx >= code.names.length) {
    throw InvalidOperandError('Name index $idx out of bounds');
  }
  final name = code.names[idx];
  final val = vm.variables[name];
  if (val == null) {
    throw UndefinedNameError("Variable '$name' is not defined");
  }
  vm.push(val);
  return "Loaded '$name'";
}

String? addHandler(GenericVM vm, Instruction instruction, CodeObject code) {
  final right = vm.pop();
  final left = vm.pop();
  if (left is IntValue && right is IntValue) {
    vm.push(IntValue(left.value + right.value));
    return '${left.value} + ${right.value} = ${left.value + right.value}';
  }
  throw const VMTypeError('ADD requires two integers');
}

String? printHandler(GenericVM vm, Instruction instruction, CodeObject code) {
  final val = vm.pop();
  final s = val.toString();
  vm.output.add(s);
  return 'Print: $s';
}

String? haltHandler(GenericVM vm, Instruction instruction, CodeObject code) {
  vm.halted = true;
  return 'HALT';
}

String? popHandler(GenericVM vm, Instruction instruction, CodeObject code) {
  final val = vm.pop();
  return 'Popped $val';
}

String? jumpHandler(GenericVM vm, Instruction instruction, CodeObject code) {
  final operand = instruction.operand;
  if (operand is! IndexOperand) {
    throw const InvalidOperandError('JUMP requires an Index operand');
  }
  vm.jumpTo(operand.index);
  return 'Jump to ${operand.index}';
}

GenericVM makeTestVm() {
  final vm = GenericVM();
  vm.registerOpcode(Opcodes.loadConst, loadConstHandler);
  vm.registerOpcode(Opcodes.storeName, storeNameHandler);
  vm.registerOpcode(Opcodes.loadName, loadNameHandler);
  vm.registerOpcode(Opcodes.add, addHandler);
  vm.registerOpcode(Opcodes.print, printHandler);
  vm.registerOpcode(Opcodes.halt, haltHandler);
  vm.registerOpcode(Opcodes.pop, popHandler);
  vm.registerOpcode(Opcodes.jump, jumpHandler);
  return vm;
}

CodeObject codeOf(List<Instruction> instructions,
        {List<Value> constants = const [], List<String> names = const []}) =>
    CodeObject(instructions: instructions, constants: constants, names: names);

void main() {
  group('basic execution', () {
    test('computes 10 plus 20', () {
      final vm = makeTestVm();
      final code = codeOf([
        const Instruction(opcode: Opcodes.loadConst, operand: IndexOperand(0)),
        const Instruction(opcode: Opcodes.loadConst, operand: IndexOperand(1)),
        const Instruction(opcode: Opcodes.add),
        const Instruction(opcode: Opcodes.halt),
      ], constants: [
        const IntValue(10),
        const IntValue(20)
      ]);
      final traces = vm.execute(code);
      expect(traces.length, equals(4));
      expect(vm.stack.length, equals(1));
      final top = vm.stack[0];
      if (top is! IntValue || top.value != 30) {
        fail('Expected Int(30), got $top');
      }
    });

    test('print output lands in order', () {
      final vm = makeTestVm();
      final code = codeOf([
        const Instruction(opcode: Opcodes.loadConst, operand: IndexOperand(0)),
        const Instruction(opcode: Opcodes.print),
        const Instruction(opcode: Opcodes.halt),
      ], constants: [
        const IntValue(42)
      ]);
      vm.execute(code);
      expect(vm.output, equals(['42']));
    });
  });

  group('stack operations', () {
    test('push pop round trips', () {
      final vm = GenericVM();
      vm.push(const IntValue(42));
      vm.push(const StrValue('hello'));
      expect(vm.stack.length, equals(2));
      final top = vm.pop();
      if (top is! StrValue || top.value != 'hello') {
        fail('Expected Str, got $top');
      }
      final next = vm.pop();
      if (next is! IntValue || next.value != 42) {
        fail('Expected Int(42), got $next');
      }
    });

    test('pop empty stack throws', () {
      final vm = GenericVM();
      expect(() => vm.pop(), throwsA(isA<StackUnderflowError>()));
    });

    test('peek does not pop', () {
      final vm = GenericVM();
      vm.push(const IntValue(99));
      final val = vm.peek();
      if (val is! IntValue || val.value != 99) {
        fail('Expected Int(99), got $val');
      }
      expect(vm.stack.length, equals(1));
    });

    test('peek empty stack throws', () {
      expect(GenericVM().peek, throwsA(isA<StackUnderflowError>()));
    });
  });

  group('call stack', () {
    test('frames push and pop', () {
      final vm = GenericVM();
      vm.pushFrame({'x': const IntValue(10)});
      expect(vm.callStack.length, equals(1));
      final restored = vm.popFrame();
      expect(restored['x'], equals(const IntValue(10)));
      expect(vm.callStack.length, equals(0));
    });

    test('max recursion depth enforced', () {
      final vm = GenericVM();
      vm.setMaxRecursionDepth(2);
      vm.pushFrame({});
      vm.pushFrame({});
      expect(() => vm.pushFrame({}), throwsA(isA<MaxRecursionError>()));
    });

    test('pop empty call stack throws', () {
      expect(GenericVM().popFrame, throwsA(isA<GenericVMError>()));
    });
  });

  group('program counter', () {
    test('advance pc twice', () {
      final vm = GenericVM();
      expect(vm.pc, equals(0));
      vm.advancePc();
      expect(vm.pc, equals(1));
      vm.advancePc();
      expect(vm.pc, equals(2));
    });

    test('jump to sets target', () {
      final vm = GenericVM();
      vm.jumpTo(42);
      expect(vm.pc, equals(42));
    });

    test('jump instruction skips code', () {
      final vm = makeTestVm();
      final code = codeOf([
        const Instruction(opcode: Opcodes.loadConst, operand: IndexOperand(0)),
        const Instruction(opcode: Opcodes.jump, operand: IndexOperand(3)),
        const Instruction(opcode: Opcodes.loadConst, operand: IndexOperand(1)),
        const Instruction(opcode: Opcodes.halt),
      ], constants: [
        const IntValue(10),
        const IntValue(20)
      ]);
      vm.execute(code);
      expect(vm.stack.length, equals(1));
      final top = vm.stack[0];
      if (top is! IntValue || top.value != 10) {
        fail('Expected Int(10), got $top');
      }
    });
  });

  group('builtins', () {
    test('register and call', () {
      final vm = GenericVM();
      vm.registerBuiltin(
          'double',
          BuiltinFunction(
              name: 'double',
              implementation: (args) {
                final first = args[0];
                if (first is IntValue) {
                  return IntValue(first.value * 2);
                }
                return const NullValue();
              }));
      final builtin = vm.getBuiltin('double');
      if (builtin == null) fail('missing builtin');
      final result = builtin.implementation([const IntValue(21)]);
      if (result is! IntValue || result.value != 42) {
        fail('Expected Int(42), got $result');
      }
    });

    test('builtin not found returns null', () {
      expect(GenericVM().getBuiltin('nonexistent'), isNull);
    });
  });

  group('configuration', () {
    test('frozen flag round trips', () {
      final vm = GenericVM();
      vm.setFrozen(true);
      expect(vm.isFrozen, isTrue);
    });

    test('frozen rejects registration', () {
      final vm = GenericVM();
      vm.setFrozen(true);
      expect(
          () => vm.registerOpcode(Opcodes.halt, haltHandler),
          throwsA(isA<StateError>().having((e) => e.message, 'message',
              contains('Cannot register opcodes on a frozen VM'))));
    });

    test('max recursion config round trips', () {
      final vm = GenericVM();
      expect(vm.maxRecursionDepth, isNull);
      vm.setMaxRecursionDepth(100);
      expect(vm.maxRecursionDepth, equals(100));
      vm.setMaxRecursionDepth(null);
      expect(vm.maxRecursionDepth, isNull);
    });

    test('reset preserves handlers', () {
      final vm = makeTestVm();
      final code = codeOf([
        const Instruction(opcode: Opcodes.loadConst, operand: IndexOperand(0)),
        const Instruction(opcode: Opcodes.halt),
      ], constants: [
        const IntValue(42)
      ]);
      vm.execute(code);
      expect(vm.stack.length, equals(1));
      expect(vm.halted, isTrue);
      vm.reset();
      expect(vm.stack.length, equals(0));
      expect(vm.pc, equals(0));
      expect(vm.halted, isFalse);
      expect(vm.output, isEmpty);
      final code2 = codeOf([
        const Instruction(opcode: Opcodes.loadConst, operand: IndexOperand(0)),
        const Instruction(opcode: Opcodes.halt),
      ], constants: [
        const IntValue(99)
      ]);
      vm.execute(code2);
      final top = vm.stack[0];
      if (top is! IntValue || top.value != 99) {
        fail('Expected Int(99), got $top');
      }
    });
  });

  group('errors', () {
    test('invalid opcode', () {
      final vm = GenericVM();
      vm.registerOpcode(Opcodes.halt, haltHandler);
      final code = codeOf([const Instruction(opcode: 0xAA)]);
      expect(() => vm.execute(code), throwsA(isA<InvalidOpcodeError>()));
    });

    test('invalid operand', () {
      final vm = makeTestVm();
      final code = codeOf([const Instruction(opcode: Opcodes.loadConst)],
          constants: [const IntValue(42)]);
      expect(() => vm.execute(code), throwsA(isA<InvalidOperandError>()));
    });

    test('undefined name', () {
      final vm = makeTestVm();
      final code = codeOf([
        const Instruction(opcode: Opcodes.loadName, operand: IndexOperand(0)),
      ], names: [
        'nonexistent'
      ]);
      expect(() => vm.execute(code), throwsA(isA<UndefinedNameError>()));
    });

    test('error display strings', () {
      expect(const StackUnderflowError('test').toString(),
          equals('StackUnderflow: test'));
      expect(const DivisionByZeroError('div').toString(),
          equals('DivisionByZero: div'));
      expect(const GenericVMError('oops').toString(), equals('Error: oops'));
    });

    test('value display strings', () {
      expect(const IntValue(42).toString(), equals('42'));
      expect(const FloatValue(3.14).toString(), equals('3.14'));
      expect(const StrValue('hi').toString(), equals('hi'));
      expect(const BoolValue(true).toString(), equals('true'));
      expect(const NullValue().toString(), equals('null'));
    });
  });

  group('stepping and state', () {
    test('step by step traces', () {
      final vm = makeTestVm();
      final code = codeOf([
        const Instruction(opcode: Opcodes.loadConst, operand: IndexOperand(0)),
        const Instruction(opcode: Opcodes.loadConst, operand: IndexOperand(1)),
        const Instruction(opcode: Opcodes.add),
        const Instruction(opcode: Opcodes.halt),
      ], constants: [
        const IntValue(5),
        const IntValue(3)
      ]);
      final trace1 = vm.step(code);
      expect(trace1.pc, equals(0));
      expect(vm.stack.length, equals(1));
      final trace2 = vm.step(code);
      expect(trace2.pc, equals(1));
      expect(vm.stack.length, equals(2));
      final trace3 = vm.step(code);
      expect(trace3.pc, equals(2));
      expect(vm.stack.length, equals(1));
      final top = vm.stack[0];
      if (top is! IntValue || top.value != 8) {
        fail('Expected Int(8), got $top');
      }
      vm.step(code);
      expect(vm.halted, isTrue);
    });

    test('store and load name', () {
      final vm = makeTestVm();
      final code = codeOf([
        const Instruction(opcode: Opcodes.loadConst, operand: IndexOperand(0)),
        const Instruction(opcode: Opcodes.storeName, operand: IndexOperand(0)),
        const Instruction(opcode: Opcodes.loadName, operand: IndexOperand(0)),
        const Instruction(opcode: Opcodes.print),
        const Instruction(opcode: Opcodes.halt),
      ], constants: [
        const IntValue(42)
      ], names: [
        'x'
      ]);
      vm.execute(code);
      expect(vm.output, equals(['42']));
      expect(vm.variables['x'], equals(const IntValue(42)));
    });

    test('inject globals merges and overwrites', () {
      final vm = GenericVM();
      vm.variables['existing'] = const IntValue(1);
      vm.variables['ctx_os'] = const StrValue('linux');
      vm.injectGlobals({
        'ctx_os': const StrValue('darwin'),
        'answer': const IntValue(42),
      });
      expect(vm.variables['existing'], equals(const IntValue(1)));
      expect(vm.variables['ctx_os'], equals(const StrValue('darwin')));
      expect(vm.variables['answer'], equals(const IntValue(42)));
    });

    test('empty program halts immediately', () {
      final vm = makeTestVm();
      final traces = vm.execute(codeOf([]));
      expect(traces, isEmpty);
    });
  });
}
