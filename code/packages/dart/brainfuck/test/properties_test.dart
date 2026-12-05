/// Property tests for the brainfuck lane over the in-lane `pbt`
/// package: translation shape laws, bracket pairing, and execution
/// determinism. Fixed seeds.
library;

import 'package:coding_adventures_brainfuck/brainfuck.dart' as bf;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_virtual_machine/virtual_machine.dart' as vm;
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

const _commands = ['>', '<', '+', '-', '.', ','];

/// A random loop-free command string over [_commands].
Gen<String> flatProgram() => Gen((rng) {
      final len = rng.bounded(30);
      final sb = StringBuffer();
      for (var i = 0; i < len; i++) {
        sb.write(_commands[rng.bounded(_commands.length)]);
      }
      return sb.toString();
    });

/// A random balanced-bracket command string (may still loop forever
/// when executed — translation-only use).
Gen<String> balancedProgram() => Gen((rng) {
      final len = rng.bounded(30);
      final sb = StringBuffer();
      var depth = 0;
      for (var i = 0; i < len; i++) {
        final roll = rng.bounded(10);
        if (roll < 2 && depth < 4) {
          sb.write('[');
          depth++;
        } else if (roll < 4 && depth > 0) {
          sb.write(']');
          depth--;
        } else {
          sb.write(_commands[rng.bounded(_commands.length)]);
        }
      }
      sb.write(']' * depth);
      return sb.toString();
    });

bool sameInstructions(vm.CodeObject a, vm.CodeObject b) {
  if (a.instructions.length != b.instructions.length) return false;
  for (var i = 0; i < a.instructions.length; i++) {
    if (a.instructions[i].opcode != b.instructions[i].opcode) {
      return false;
    }
    if (a.instructions[i].operand != b.instructions[i].operand) {
      return false;
    }
  }
  return true;
}

bool sameResult(bf.BrainfuckResult a, bf.BrainfuckResult b) {
  if (a.output != b.output || a.dp != b.dp || a.steps != b.steps) {
    return false;
  }
  if (a.tape.length != b.tape.length) return false;
  for (var i = 0; i < a.tape.length; i++) {
    if (a.tape[i] != b.tape[i]) return false;
  }
  return true;
}

void main() {
  group('properties', () {
    test('instruction count is commands plus halt', () {
      check(
        'count-law',
        checkProperty<String>(
          BigInt.from(701),
          PbtOptions(numTests: 300, seed: BigInt.from(701)),
          (rng) => balancedProgram().sample(rng),
          (src) {
            final code = bf.translate(src);
            var commands = 0;
            for (final rune in src.runes) {
              if ('><+-.,[]'.runes.contains(rune)) commands++;
            }
            return code.instructions.length == commands + 1 &&
                code.instructions.last.opcode == bf.opHalt;
          },
        ),
      );
    });

    test('bracket targets pair consistently', () {
      check(
        'pair-law',
        checkProperty<String>(
          BigInt.from(702),
          PbtOptions(numTests: 300, seed: BigInt.from(702)),
          (rng) => balancedProgram().sample(rng),
          (src) {
            final code = bf.translate(src);
            final instrs = code.instructions;
            for (var i = 0; i < instrs.length; i++) {
              final op = instrs[i].operand;
              if (instrs[i].opcode == bf.opLoopStart) {
                if (op is! vm.IndexOperand) return false;
                // Target is past the matching end: the instruction
                // just before it must be the paired LOOP_END.
                final t = op.index;
                if (t < 1 || t > instrs.length) return false;
                if (instrs[t - 1].opcode != bf.opLoopEnd) return false;
                final back = instrs[t - 1].operand;
                if (back != vm.IndexOperand(i)) return false;
              }
              if (instrs[i].opcode == bf.opLoopEnd) {
                if (op is! vm.IndexOperand) return false;
                if (op.index < 0 || op.index >= i) return false;
                if (instrs[op.index].opcode != bf.opLoopStart) {
                  return false;
                }
              }
            }
            return true;
          },
        ),
      );
    });

    test('translate is deterministic', () {
      check(
        'translate-det',
        checkProperty<String>(
          BigInt.from(703),
          PbtOptions(numTests: 300, seed: BigInt.from(703)),
          (rng) => balancedProgram().sample(rng),
          (src) => sameInstructions(bf.translate(src), bf.translate(src)),
        ),
      );
    });

    test('flat execution is deterministic', () {
      check(
        'exec-det',
        checkProperty<String>(
          BigInt.from(704),
          PbtOptions(numTests: 200, seed: BigInt.from(704)),
          (rng) => flatProgram().sample(rng),
          (src) {
            // Loop-free programs always terminate.
            final a = bf.executeBrainfuck(src, 'abc');
            final b = bf.executeBrainfuck(src, 'abc');
            return sameResult(a, b);
          },
        ),
      );
    });

    test('echo programs echo their input', () {
      check(
        'echo-law',
        checkProperty<BigInt>(
          BigInt.from(705),
          PbtOptions(numTests: 100, seed: BigInt.from(705)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(20)).sample(rng),
          (n) {
            final k = n.toInt();
            final input =
                List.generate(k, (i) => String.fromCharCode(65 + i)).join();
            final result = bf.executeBrainfuck(',.' * k, input);
            return result.output == input;
          },
        ),
      );
    });

    test('clear loop zeroes the cell', () {
      check(
        'clear-law',
        checkProperty<BigInt>(
          BigInt.from(706),
          PbtOptions(numTests: 100, seed: BigInt.from(706)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(300)).sample(rng),
          (n) {
            final result = bf.executeBrainfuck('${'+' * n.toInt()}[-]', '');
            return result.tape[0] == 0;
          },
        ),
      );
    });
  });
}
