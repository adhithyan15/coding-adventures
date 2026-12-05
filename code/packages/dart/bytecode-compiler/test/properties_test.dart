/// Property tests for the bytecode-compiler lane over the in-lane `pbt`
/// package: emission indexing, pool laws, scope save/restore, and compile
/// determinism. Fixed seeds.
library;

import 'package:coding_adventures_bytecode_compiler/bytecode_compiler.dart'
    as bc;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_virtual_machine/virtual_machine.dart' as vm;
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

/// A recording handler: emits one HALT per visited node.
void recordingHandler(bc.GenericCompiler compiler, bc.ASTNode node) {
  compiler.emit(vm.Opcodes.halt);
  for (final child in node.children) {
    compiler.compileNode(child);
  }
}

Gen<bc.ASTNode> anyTree(int maxDepth, int maxWidth) {
  bc.ASTNode gen(SplitMix64 rng, int depth) {
    final rule = 'r${rng.bounded(3)}';
    final kids = <bc.ASTChild>[];
    if (depth < maxDepth) {
      final width = rng.bounded(maxWidth + 1);
      for (var i = 0; i < width; i++) {
        if (rng.bounded(2) == 0) {
          kids.add(bc.NodeChild(gen(rng, depth + 1)));
        } else {
          kids.add(bc.TokenChild(bc.TokenNode(
              tokenType: 'T${rng.bounded(2)}', value: 'v${rng.bounded(4)}')));
        }
      }
    }
    return bc.ASTNode(ruleName: rule, children: kids);
  }

  return Gen((rng) => gen(rng, 0));
}

int countNodes(bc.ASTNode node) {
  var n = 1;
  for (final child in node.children) {
    if (child is bc.NodeChild) n += countNodes(child.node);
  }
  return n;
}

bool sameCode(vm.CodeObject a, vm.CodeObject b) =>
    a.instructions.length == b.instructions.length &&
    a.constants.length == b.constants.length &&
    a.names.length == b.names.length &&
    List.generate(
            a.instructions.length,
            (i) =>
                a.instructions[i].opcode == b.instructions[i].opcode &&
                a.instructions[i].operand == b.instructions[i].operand)
        .every((e) => e);

void main() {
  group('properties', () {
    test('emit indices are sequential', () {
      check(
        'emit-seq',
        checkProperty<BigInt>(
          BigInt.from(601),
          PbtOptions(numTests: 200, seed: BigInt.from(601)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(50)).sample(rng),
          (n) {
            final compiler = bc.GenericCompiler();
            for (var i = 0; i < n.toInt(); i++) {
              final idx = compiler.emit(vm.Opcodes.halt);
              if (idx != i) return false;
            }
            return compiler.currentOffset() == n.toInt();
          },
        ),
      );
    });

    test('name dedup is idempotent, constants are not', () {
      check(
        'pool-laws',
        checkProperty<BigInt>(
          BigInt.from(602),
          PbtOptions(numTests: 200, seed: BigInt.from(602)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(50)).sample(rng),
          (n) {
            final compiler = bc.GenericCompiler();
            for (var i = 0; i < n.toInt(); i++) {
              if (compiler.addName('same') != 0) return false;
              if (compiler.addConstant(const vm.IntValue(7)) != i) {
                return false;
              }
            }
            return compiler.names.length == (n.toInt() == 0 ? 0 : 1) &&
                compiler.constants.length == n.toInt();
          },
        ),
      );
    });

    test('patch round-trips the target', () {
      check(
        'patch-rt',
        checkProperty<BigInt>(
          BigInt.from(603),
          PbtOptions(numTests: 200, seed: BigInt.from(603)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(50)).sample(rng),
          (n) {
            final compiler = bc.GenericCompiler();
            final jumps = <int>[];
            for (var i = 0; i < n.toInt(); i++) {
              jumps.add(compiler.emitJump(vm.Opcodes.jump));
            }
            for (var i = 0; i < jumps.length; i++) {
              compiler.patchJump(jumps[i], i * 3);
            }
            for (var i = 0; i < jumps.length; i++) {
              final op = compiler.instructions[jumps[i]].operand;
              if (op != vm.IndexOperand(i * 3)) return false;
            }
            return true;
          },
        ),
      );
    });

    test('scope exit restores the parent exactly', () {
      check(
        'scope-restore',
        checkProperty<BigInt>(
          BigInt.from(604),
          PbtOptions(numTests: 200, seed: BigInt.from(604)),
          (rng) => Gen.integer(BigInt.zero, BigInt.from(30)).sample(rng),
          (n) {
            final compiler = bc.GenericCompiler();
            for (var i = 0; i < n.toInt(); i++) {
              compiler.emit(vm.Opcodes.halt);
              compiler.addConstant(vm.IntValue(i));
              compiler.addName('top$i');
            }
            final beforeInstr = List.of(compiler.instructions);
            final beforeConsts = List.of(compiler.constants);
            final beforeNames = List.of(compiler.names);
            compiler.enterScope(['p']);
            compiler.emit(vm.Opcodes.add);
            compiler.addConstant(const vm.IntValue(0));
            compiler.addName('inner');
            compiler.exitScope();
            if (compiler.instructions.length != beforeInstr.length) {
              return false;
            }
            for (var i = 0; i < beforeInstr.length; i++) {
              if (compiler.instructions[i] != beforeInstr[i]) {
                return false;
              }
            }
            if (compiler.constants.length != beforeConsts.length) {
              return false;
            }
            for (var i = 0; i < beforeConsts.length; i++) {
              if (compiler.constants[i] != beforeConsts[i]) return false;
            }
            if (compiler.names.length != beforeNames.length) return false;
            for (var i = 0; i < beforeNames.length; i++) {
              if (compiler.names[i] != beforeNames[i]) return false;
            }
            return compiler.scope == null;
          },
        ),
      );
    });

    test('compile is deterministic and visits every node', () {
      check(
        'compile-det',
        checkProperty<bc.ASTNode>(
          BigInt.from(605),
          PbtOptions(numTests: 200, seed: BigInt.from(605)),
          (rng) => anyTree(4, 3).sample(rng),
          (ast) {
            vm.CodeObject run() {
              final compiler = bc.GenericCompiler();
              for (var r = 0; r < 3; r++) {
                compiler.registerRule('r$r', recordingHandler);
              }
              return compiler.compile(ast, vm.Opcodes.halt);
            }

            final a = run();
            final b = run();
            if (!sameCode(a, b)) return false;
            // One HALT per node plus the trailing halt.
            return a.instructions.length == countNodes(ast) + 1;
          },
        ),
      );
    });
  });
}
