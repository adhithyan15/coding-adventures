/// Property tests for the virtual-machine lane over the in-lane `pbt`
/// package: determinism, step/execute equivalence, and stack laws over
/// generated programs. Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_virtual_machine/virtual_machine.dart' as vm;
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

/// Registers a small total arithmetic machine (all handlers total).
void registerArith(vm.GenericVM machine) {
  machine.registerOpcode(vm.Opcodes.loadConst, (machine, instruction, code) {
    final operand = instruction.operand;
    if (operand is! vm.IndexOperand) {
      throw const vm.InvalidOperandError('need index');
    }
    if (operand.index < 0 || operand.index >= code.constants.length) {
      throw const vm.InvalidOperandError('constant out of bounds');
    }
    machine.push(code.constants[operand.index]);
    return null;
  });
  machine.registerOpcode(vm.Opcodes.add, (machine, instruction, code) {
    final b = machine.pop();
    final a = machine.pop();
    if (a is vm.IntValue && b is vm.IntValue) {
      machine.push(vm.IntValue(a.value + b.value));
      return null;
    }
    throw const vm.VMTypeError('need ints');
  });
  machine.registerOpcode(vm.Opcodes.halt, (machine, instruction, code) {
    machine.halted = true;
    return null;
  });
}

Gen<vm.CodeObject> arithProgram() => Gen((rng) {
      // Straight-line: pushes then adds, always well-formed.
      final pushes = 1 + rng.bounded(5);
      final consts = <vm.Value>[];
      final program = <vm.Instruction>[];
      for (var i = 0; i < pushes; i++) {
        final v = Gen.integer(BigInt.from(-1000), BigInt.from(1000))
            .sample(rng)
            .toInt();
        consts.add(vm.IntValue(v));
        program.add(vm.Instruction(
            opcode: vm.Opcodes.loadConst, operand: vm.IndexOperand(i)));
      }
      for (var i = 0; i < pushes - 1; i++) {
        program.add(const vm.Instruction(opcode: vm.Opcodes.add));
      }
      program.add(const vm.Instruction(opcode: vm.Opcodes.halt));
      return vm.CodeObject(instructions: program, constants: consts, names: []);
    });

void main() {
  group('properties', () {
    test('execute is deterministic', () {
      check(
        'determinism',
        checkProperty<vm.CodeObject>(
          BigInt.from(501),
          PbtOptions(numTests: 200, seed: BigInt.from(501)),
          (rng) => arithProgram().sample(rng),
          (code) {
            List<vm.VMTrace> run() {
              final machine = vm.GenericVM();
              registerArith(machine);
              return machine.execute(code);
            }

            final a = run();
            final b = run();
            if (a.length != b.length) return false;
            for (var i = 0; i < a.length; i++) {
              if (a[i].pc != b[i].pc) return false;
              if (a[i].description != b[i].description) return false;
            }
            return true;
          },
        ),
      );
    });

    test('step sequence matches execute', () {
      check(
        'step-execute',
        checkProperty<vm.CodeObject>(
          BigInt.from(502),
          PbtOptions(numTests: 200, seed: BigInt.from(502)),
          (rng) => arithProgram().sample(rng),
          (code) {
            final machine1 = vm.GenericVM();
            registerArith(machine1);
            final traces = machine1.execute(code);
            final machine2 = vm.GenericVM();
            registerArith(machine2);
            for (var i = 0; i < traces.length; i++) {
              final t = machine2.step(code);
              if (t.pc != traces[i].pc) return false;
              if (t.description != traces[i].description) return false;
            }
            if (machine1.stack.length != machine2.stack.length) {
              return false;
            }
            for (var i = 0; i < machine1.stack.length; i++) {
              if (machine1.stack[i] != machine2.stack[i]) return false;
            }
            return true;
          },
        ),
      );
    });

    test('arithmetic result matches oracle sum', () {
      check(
        'arith-oracle',
        checkProperty<vm.CodeObject>(
          BigInt.from(503),
          PbtOptions(numTests: 200, seed: BigInt.from(503)),
          (rng) => arithProgram().sample(rng),
          (code) {
            var want = BigInt.zero;
            for (final c in code.constants) {
              want += BigInt.from((c as vm.IntValue).value);
            }
            final machine = vm.GenericVM();
            registerArith(machine);
            machine.execute(code);
            if (machine.stack.length != 1) return false;
            final top = machine.stack[0];
            return top is vm.IntValue && BigInt.from(top.value) == want;
          },
        ),
      );
    });

    test('reset restores initial state', () {
      check(
        'reset-law',
        checkProperty<vm.CodeObject>(
          BigInt.from(504),
          PbtOptions(numTests: 200, seed: BigInt.from(504)),
          (rng) => arithProgram().sample(rng),
          (code) {
            final machine = vm.GenericVM();
            registerArith(machine);
            machine.execute(code);
            machine.reset();
            return machine.pc == 0 &&
                machine.stack.isEmpty &&
                machine.variables.isEmpty &&
                machine.output.isEmpty &&
                !machine.halted;
          },
        ),
      );
    });

    test('typed stack is lifo', () {
      check(
        'typed-lifo',
        checkProperty<BigInt>(
          BigInt.from(505),
          PbtOptions(numTests: 200, seed: BigInt.from(505)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(100)).sample(rng),
          (n) {
            final machine = vm.GenericVM();
            for (var i = 0; i < n.toInt(); i++) {
              machine.pushTyped(
                  vm.TypedVMValue(valueType: i % 4, value: vm.IntValue(i)));
            }
            for (var i = n.toInt() - 1; i >= 0; i--) {
              final v = machine.popTyped();
              if (v !=
                  vm.TypedVMValue(valueType: i % 4, value: vm.IntValue(i))) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
