/// Property tests for the starlark-ast-to-bytecode-compiler lane
/// over the in-lane `pbt` package: determinism, emission laws, and
/// jump-target validity over generated well-formed ASTs. Fixed seeds.
library;

import 'package:coding_adventures_bytecode_compiler/bytecode_compiler.dart'
    as bc;
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_starlark_ast_to_bytecode_compiler/starlark_ast_to_bytecode_compiler.dart'
    as slbc;
import 'package:coding_adventures_starlark_compiler/starlark_compiler.dart'
    as sl;
import 'package:coding_adventures_virtual_machine/virtual_machine.dart' as vm;
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

bc.ASTChild tok(String type, String value) =>
    bc.TokenChild(bc.TokenNode(tokenType: type, value: value));

bc.ASTChild intAtom(int v) =>
    bc.NodeChild(bc.ASTNode(ruleName: 'atom', children: [
      tok('INT', '$v'),
    ]));

Gen<bc.ASTNode> exprGen(int depth) => Gen((rng) {
      bc.ASTNode gen(int d) {
        if (d <= 0) {
          return bc.ASTNode(ruleName: 'atom', children: [
            tok('INT', '${rng.bounded(100)}'),
          ]);
        }
        switch (rng.bounded(6)) {
          case 0:
            return bc.ASTNode(ruleName: 'arith', children: [
              bc.NodeChild(gen(d - 1)),
              tok('PLUS', '+'),
              bc.NodeChild(gen(d - 1)),
            ]);
          case 1:
            return bc.ASTNode(ruleName: 'term', children: [
              bc.NodeChild(gen(d - 1)),
              tok('STAR', '*'),
              bc.NodeChild(gen(d - 1)),
            ]);
          case 2:
            return bc.ASTNode(ruleName: 'comparison', children: [
              bc.NodeChild(gen(d - 1)),
              bc.NodeChild(bc.ASTNode(ruleName: 'comp_op', children: [
                tok('EQUALS_EQUALS', '=='),
              ])),
              bc.NodeChild(gen(d - 1)),
            ]);
          case 3:
            return bc.ASTNode(ruleName: 'not_expr', children: [
              tok('NOT', 'not'),
              bc.NodeChild(gen(d - 1)),
            ]);
          case 4:
            return bc.ASTNode(ruleName: 'list_expr', children: [
              tok('LBRACKET', '['),
              bc.NodeChild(bc.ASTNode(ruleName: 'list_body', children: [
                bc.NodeChild(gen(d - 1)),
              ])),
              tok('RBRACKET', ']'),
            ]);
          default:
            return bc.ASTNode(ruleName: 'atom', children: [
              tok('INT', '${rng.bounded(100)}'),
            ]);
        }
      }

      return gen(depth);
    });

String fingerprint(vm.CodeObject code) {
  final sb = StringBuffer();
  for (final instr in code.instructions) {
    sb.write('${instr.opcode}:${instr.operand};');
  }
  sb.write('|');
  for (final c in code.constants) {
    sb.write('$c;');
  }
  sb.write('|${code.names.join(',')}');
  return sb.toString();
}

vm.CodeObject compileWithHalt(bc.ASTNode root) {
  final compiler = slbc.createStarlarkCompiler();
  return compiler.compile(root, sl.Op.halt.byteValue);
}

void main() {
  group('properties', () {
    test('compile is deterministic', () {
      check(
        'compile-det',
        checkProperty<bc.ASTNode>(
          BigInt.from(801),
          PbtOptions(numTests: 200, seed: BigInt.from(801)),
          (rng) => exprGen(4).sample(rng),
          (root) =>
              fingerprint(compileWithHalt(root)) ==
              fingerprint(compileWithHalt(root)),
        ),
      );
    });

    test('int atoms round-trip their value', () {
      check(
        'int-rt',
        checkProperty<BigInt>(
          BigInt.from(802),
          PbtOptions(numTests: 200, seed: BigInt.from(802)),
          (rng) => Gen.integer(BigInt.from(-1000000), BigInt.from(1000000))
              .sample(rng),
          (n) {
            final code =
                compileWithHalt(bc.ASTNode(ruleName: 'atom', children: [
              tok('INT', '$n'),
            ]));
            if (code.instructions.length != 2) return false;
            if (code.instructions[0].opcode != sl.Op.loadConst.byteValue) {
              return false;
            }
            final constant = code.constants[0];
            return constant is vm.IntValue && BigInt.from(constant.value) == n;
          },
        ),
      );
    });

    test('arith chains emit one add per operator', () {
      check(
        'arith-law',
        checkProperty<BigInt>(
          BigInt.from(803),
          PbtOptions(numTests: 200, seed: BigInt.from(803)),
          (rng) => Gen.integer(BigInt.from(2), BigInt.from(8)).sample(rng),
          (n) {
            final k = n.toInt();
            final kids = <bc.ASTChild>[intAtom(1)];
            for (var i = 1; i < k; i++) {
              kids.add(tok('PLUS', '+'));
              kids.add(intAtom(i));
            }
            final code =
                compileWithHalt(bc.ASTNode(ruleName: 'arith', children: kids));
            // k loads + (k-1) adds + halt.
            if (code.instructions.length != 2 * k) return false;
            var adds = 0;
            for (final instr in code.instructions) {
              if (instr.opcode == sl.Op.add.byteValue) adds++;
            }
            return adds == k - 1;
          },
        ),
      );
    });

    test('jump targets land in bounds', () {
      check(
        'jump-bounds',
        checkProperty<bc.ASTNode>(
          BigInt.from(804),
          PbtOptions(numTests: 200, seed: BigInt.from(804)),
          (rng) => exprGen(4).sample(rng),
          (root) {
            // Wrap in an if + ternary + boolean soup so jumps occur.
            final wrapped = bc.ASTNode(ruleName: 'file', children: [
              bc.NodeChild(bc.ASTNode(ruleName: 'if_stmt', children: [
                tok('IF', 'if'),
                bc.NodeChild(root),
                tok('COLON', ':'),
                bc.NodeChild(bc.ASTNode(ruleName: 'suite', children: [
                  bc.NodeChild(bc.ASTNode(ruleName: 'or_expr', children: [
                    bc.NodeChild(bc.ASTNode(
                        ruleName: 'atom', children: [tok('NAME', 'a')])),
                    bc.NodeChild(bc.ASTNode(
                        ruleName: 'atom', children: [tok('NAME', 'b')])),
                  ])),
                ])),
              ])),
            ]);
            final code = compileWithHalt(wrapped);
            const jumpOps = {
              0x40, // Jump
              0x41, // JumpIfFalse
              0x43, // JumpIfFalseOrPop
              0x44, // JumpIfTrueOrPop
              0x81, // ForIter
            };
            for (final instr in code.instructions) {
              if (!jumpOps.contains(instr.opcode)) continue;
              final operand = instr.operand;
              if (operand is! vm.IndexOperand) return false;
              if (operand.index < 0 ||
                  operand.index > code.instructions.length) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('tuple width matches element count', () {
      check(
        'tuple-law',
        checkProperty<BigInt>(
          BigInt.from(805),
          PbtOptions(numTests: 200, seed: BigInt.from(805)),
          (rng) => Gen.integer(BigInt.from(2), BigInt.from(8)).sample(rng),
          (n) {
            final k = n.toInt();
            final kids = <bc.ASTChild>[];
            for (var i = 0; i < k; i++) {
              if (i > 0) kids.add(tok('COMMA', ','));
              kids.add(bc.NodeChild(
                  bc.ASTNode(ruleName: 'expression', children: [intAtom(i)])));
            }
            final code = compileWithHalt(
                bc.ASTNode(ruleName: 'expression_list', children: kids));
            final tuples = [
              for (final instr in code.instructions)
                if (instr.opcode == sl.Op.buildTuple.byteValue) instr,
            ];
            if (tuples.length != 1) return false;
            return tuples[0].operand == vm.IndexOperand(k);
          },
        ),
      );
    });
  });
}
