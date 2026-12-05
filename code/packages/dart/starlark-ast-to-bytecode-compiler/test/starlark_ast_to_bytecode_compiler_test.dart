/// Port of the reference `starlark-ast-to-bytecode-compiler` suite
/// (96 tests). The reference's private helpers (`op`,
/// `parse_string_literal`, `extract_simple_name`) are pinned through
/// the behavior they produce, never as new API.
library;

import 'package:coding_adventures_bytecode_compiler/bytecode_compiler.dart';
import 'package:coding_adventures_starlark_ast_to_bytecode_compiler/starlark_ast_to_bytecode_compiler.dart';
import 'package:coding_adventures_starlark_compiler/starlark_compiler.dart';
import 'package:coding_adventures_virtual_machine/virtual_machine.dart';
import 'package:test/test.dart';

/// A token AST child.
ASTChild tok(String tokenType, String value) =>
    TokenChild(TokenNode(tokenType: tokenType, value: value));

/// A node AST child.
ASTChild nd(String ruleName, List<ASTChild> children) =>
    NodeChild(ASTNode(ruleName: ruleName, children: children));

/// A bare AST node.
ASTNode ast(String ruleName, List<ASTChild> children) =>
    ASTNode(ruleName: ruleName, children: children);

/// Compiles [root] with a trailing HALT.
CodeObject compile(ASTNode root) {
  final compiler = createStarlarkCompiler();
  return compiler.compile(root, Op.halt.byteValue);
}

/// Compiles [root] without HALT.
CodeObject compileNoHalt(ASTNode root) {
  final compiler = createStarlarkCompiler();
  return compiler.compile(root);
}

/// Wraps [inner] as `expression > inner`.
ASTChild exprOf(ASTChild inner) => nd('expression', [inner]);

/// Wraps [inner] as `expression_list > expression > inner`.
ASTChild exprListOf(ASTChild inner) => nd('expression_list', [exprOf(inner)]);

/// An `atom` node for the integer [value].
ASTChild intAtom(String value) => nd('atom', [tok('INT', value)]);

/// An `atom` node for the name [value].
ASTChild nameAtom(String value) => nd('atom', [tok('NAME', value)]);

/// Whether any instruction uses opcode [op].
bool hasOpcode(CodeObject code, Op op) =>
    code.instructions.any((i) => i.opcode == op.byteValue);

/// The operand index of instruction [i], failing otherwise.
int indexOperand(CodeObject code, int i) {
  final operand = code.instructions[i].operand;
  if (operand is! IndexOperand) {
    fail('Expected Index operand at $i, got $operand');
  }
  return operand.index;
}

void main() {
  group('op bridge', () {
    test('op conversion', () {
      // The reference pins `op(Op::X)` discriminants directly; here the
      // same four byte values are pinned through emitted instructions.
      final loadConst = compile(ast('atom', [tok('INT', '1')]));
      expect(loadConst.instructions[0].opcode, equals(0x01));
      final add = compile(ast('arith', [
        intAtom('1'),
        tok('PLUS', '+'),
        intAtom('2'),
      ]));
      expect(add.instructions[2].opcode, equals(0x20));
      final halt = compile(ast('pass_stmt', [tok('PASS', 'pass')]));
      expect(halt.instructions[0].opcode, equals(0xFF));
      final jump = compile(ast('break_stmt', [tok('BREAK', 'break')]));
      expect(jump.instructions[0].opcode, equals(0x40));
      // And the bridge itself is the byte value everywhere.
      expect(Op.loadConst.byteValue, equals(0x01));
      expect(Op.add.byteValue, equals(0x20));
      expect(Op.halt.byteValue, equals(0xFF));
      expect(Op.jump.byteValue, equals(0x40));
    });
  });

  group('string literals', () {
    test('double quotes', () {
      final code = compile(ast('atom', [tok('STRING', '"hello"')]));
      final constant = code.constants[0];
      if (constant is! StrValue || constant.value != 'hello') {
        fail('Expected Str(hello), got $constant');
      }
    });

    test('single quotes', () {
      final code = compile(ast('atom', [tok('STRING', "'world'")]));
      final constant = code.constants[0];
      if (constant is! StrValue || constant.value != 'world') {
        fail('Expected Str(world), got $constant');
      }
    });

    test('escapes', () {
      for (final pair in [
        (r'"a\nb"', 'a\nb'),
        (r'"a\tb"', 'a\tb'),
        (r'"a\\b"', r'a\b'),
      ]) {
        final code = compile(ast('atom', [tok('STRING', pair.$1)]));
        final constant = code.constants[0];
        if (constant is! StrValue || constant.value != pair.$2) {
          fail('Expected Str(${pair.$2}), got $constant');
        }
      }
    });

    test('triple quotes', () {
      final code = compile(ast('atom', [tok('STRING', '"""multi\nline"""')]));
      final constant = code.constants[0];
      if (constant is! StrValue || constant.value != 'multi\nline') {
        fail('Expected multiline Str, got $constant');
      }
    });
  });

  group('simple names', () {
    test('extract simple name', () {
      // Behavioral pin: a chained LHS stores under the unwrapped name.
      final code = compile(ast('assign_stmt', [
        nd('expression_list', [
          nd('expression', [
            nd('atom', [tok('NAME', 'x')])
          ])
        ]),
        nd('assign_op', [tok('EQUALS', '=')]),
        exprListOf(intAtom('42')),
      ]));
      expect(code.names, equals(['x']));
    });

    test('extract simple name not a name', () {
      // A non-name LHS stores nothing.
      final code = compile(ast('assign_stmt', [
        nd('expression_list', [
          nd('expression', [
            nd('atom', [tok('INT', '42')])
          ])
        ]),
        nd('assign_op', [tok('EQUALS', '=')]),
        exprListOf(intAtom('1')),
      ]));
      expect(code.instructions.length, equals(2)); // LOAD_CONST + HALT
      expect(code.names, isEmpty);
    });

    test('extract simple name multiple children', () {
      // A multi-child LHS takes the tuple-unpacking path.
      final code = compile(ast('assign_stmt', [
        nd('expression_list', [
          nd('expression', [nameAtom('a')]),
          tok('COMMA', ','),
          nd('expression', [nameAtom('b')]),
        ]),
        nd('assign_op', [tok('EQUALS', '=')]),
        exprListOf(intAtom('1')),
      ]));
      expect(hasOpcode(code, Op.unpackSequence), isTrue);
    });
  });

  group('atoms', () {
    test('compile empty file', () {
      final code = compile(ast('file', [tok('NEWLINE', '\n')]));
      expect(code.instructions.length, equals(1)); // Just HALT
      expect(code.instructions[0].opcode, equals(Op.halt.byteValue));
    });

    test('compile atom int', () {
      final code = compile(ast('atom', [tok('INT', '42')]));
      expect(code.instructions.length, equals(2)); // LOAD_CONST + HALT
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      final constant = code.constants[0];
      if (constant is! IntValue || constant.value != 42) {
        fail('Expected Int(42), got $constant');
      }
    });

    test('compile atom negative int', () {
      final code = compile(ast('factor', [
        tok('MINUS', '-'),
        nd('atom', [tok('INT', '5')]),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions[1].opcode, equals(Op.negate.byteValue));
    });

    test('compile atom float', () {
      final code = compile(ast('atom', [tok('FLOAT', '3.14')]));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      final constant = code.constants[0];
      if (constant is! FloatValue) {
        fail('Expected Float(3.14), got $constant');
      }
      expect((constant.value - 3.14).abs(),
          lessThan(2.220446049250313e-16)); // f64::EPSILON
    });

    test('compile atom string', () {
      final code = compile(ast('atom', [tok('STRING', '"hello"')]));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      final constant = code.constants[0];
      if (constant is! StrValue || constant.value != 'hello') {
        fail('Expected Str("hello"), got $constant');
      }
    });

    test('compile atom adjacent strings', () {
      final code = compile(ast('atom', [
        tok('STRING', '"hello "'),
        tok('STRING', '"world"'),
      ]));
      final constant = code.constants[0];
      if (constant is! StrValue || constant.value != 'hello world') {
        fail('Expected concatenated string, got $constant');
      }
    });

    test('compile atom true', () {
      final code = compile(ast('atom', [tok('NAME', 'True')]));
      expect(code.instructions[0].opcode, equals(Op.loadTrue.byteValue));
    });

    test('compile atom false', () {
      final code = compile(ast('atom', [tok('NAME', 'False')]));
      expect(code.instructions[0].opcode, equals(Op.loadFalse.byteValue));
    });

    test('compile atom none', () {
      final code = compile(ast('atom', [tok('NAME', 'None')]));
      expect(code.instructions[0].opcode, equals(Op.loadNone.byteValue));
    });

    test('compile atom variable', () {
      final code = compile(ast('atom', [tok('NAME', 'x')]));
      expect(code.instructions[0].opcode, equals(Op.loadName.byteValue));
      expect(code.names, equals(['x']));
    });

    test('compile atom keyword token true', () {
      final code = compile(ast('atom', [tok('TRUE', 'True')]));
      expect(code.instructions[0].opcode, equals(Op.loadTrue.byteValue));
    });

    test('compile atom keyword token false', () {
      final code = compile(ast('atom', [tok('FALSE', 'False')]));
      expect(code.instructions[0].opcode, equals(Op.loadFalse.byteValue));
    });

    test('compile atom keyword token none', () {
      final code = compile(ast('atom', [tok('NONE', 'None')]));
      expect(code.instructions[0].opcode, equals(Op.loadNone.byteValue));
    });
  });

  group('binary operations', () {
    test('compile arith add', () {
      final code = compile(ast('arith', [
        intAtom('1'),
        tok('PLUS', '+'),
        intAtom('2'),
      ]));
      // LOAD_CONST 0, LOAD_CONST 1, ADD, HALT
      expect(code.instructions.length, equals(4));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions[1].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions[2].opcode, equals(Op.add.byteValue));
    });

    test('compile arith sub', () {
      final code = compile(ast('arith', [
        intAtom('10'),
        tok('MINUS', '-'),
        intAtom('3'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.sub.byteValue));
    });

    test('compile term mul', () {
      final code = compile(ast('term', [
        intAtom('4'),
        tok('STAR', '*'),
        intAtom('5'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.mul.byteValue));
    });

    test('compile term div', () {
      final code = compile(ast('term', [
        intAtom('10'),
        tok('SLASH', '/'),
        intAtom('2'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.div.byteValue));
    });

    test('compile term floor div', () {
      final code = compile(ast('term', [
        intAtom('7'),
        tok('FLOOR_DIV', '//'),
        intAtom('2'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.floorDiv.byteValue));
    });

    test('compile term mod', () {
      final code = compile(ast('term', [
        intAtom('7'),
        tok('PERCENT', '%'),
        intAtom('3'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.mod.byteValue));
    });

    test('compile power', () {
      final code = compile(ast('power', [
        intAtom('2'),
        intAtom('8'),
      ]));
      // LOAD_CONST, LOAD_CONST, POWER, HALT
      expect(code.instructions[2].opcode, equals(Op.power.byteValue));
    });

    test('compile bitwise and', () {
      final code = compile(ast('bitwise_and', [
        intAtom('6'),
        tok('AMP', '&'),
        intAtom('3'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.bitAnd.byteValue));
    });

    test('compile bitwise or', () {
      final code = compile(ast('bitwise_or', [
        intAtom('4'),
        tok('PIPE', '|'),
        intAtom('2'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.bitOr.byteValue));
    });

    test('compile bitwise xor', () {
      final code = compile(ast('bitwise_xor', [
        intAtom('5'),
        tok('CARET', '^'),
        intAtom('3'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.bitXor.byteValue));
    });

    test('compile shift left', () {
      final code = compile(ast('shift', [
        intAtom('1'),
        tok('LEFT_SHIFT', '<<'),
        intAtom('4'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.lShift.byteValue));
    });

    test('compile shift right', () {
      final code = compile(ast('shift', [
        intAtom('16'),
        tok('RIGHT_SHIFT', '>>'),
        intAtom('2'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.rShift.byteValue));
    });

    test('compile arith chained', () {
      // 1 + 2 + 3
      final code = compile(ast('arith', [
        intAtom('1'),
        tok('PLUS', '+'),
        intAtom('2'),
        tok('PLUS', '+'),
        intAtom('3'),
      ]));
      // LOAD 1, LOAD 2, ADD, LOAD 3, ADD, HALT
      expect(code.instructions.length, equals(6));
      expect(code.instructions[2].opcode, equals(Op.add.byteValue));
      expect(code.instructions[4].opcode, equals(Op.add.byteValue));
    });
  });

  group('unary operations', () {
    test('compile factor negate', () {
      final code = compile(ast('factor', [
        tok('MINUS', '-'),
        nd('atom', [tok('INT', '5')]),
      ]));
      expect(code.instructions[1].opcode, equals(Op.negate.byteValue));
    });

    test('compile factor bitnot', () {
      final code = compile(ast('factor', [
        tok('TILDE', '~'),
        nd('atom', [tok('INT', '5')]),
      ]));
      expect(code.instructions[1].opcode, equals(Op.bitNot.byteValue));
    });

    test('compile factor unary plus', () {
      // unary + is a no-op
      final code = compile(ast('factor', [
        tok('PLUS', '+'),
        nd('atom', [tok('INT', '5')]),
      ]));
      // Should just have LOAD_CONST (no extra opcode) + HALT
      expect(code.instructions.length, equals(2));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
    });

    test('compile factor single', () {
      final code = compile(ast('factor', [
        nd('atom', [tok('INT', '3')]),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions.length, equals(2));
    });
  });

  group('comparisons', () {
    test('compile comparison eq', () {
      final code = compile(ast('comparison', [
        intAtom('1'),
        nd('comp_op', [tok('EQUALS_EQUALS', '==')]),
        intAtom('1'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.cmpEq.byteValue));
    });

    test('compile comparison ne', () {
      final code = compile(ast('comparison', [
        intAtom('1'),
        nd('comp_op', [tok('NOT_EQUALS', '!=')]),
        intAtom('2'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.cmpNe.byteValue));
    });

    test('compile comparison lt', () {
      final code = compile(ast('comparison', [
        intAtom('1'),
        nd('comp_op', [tok('LESS_THAN', '<')]),
        intAtom('2'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.cmpLt.byteValue));
    });

    test('compile comparison gt', () {
      final code = compile(ast('comparison', [
        intAtom('2'),
        nd('comp_op', [tok('GREATER_THAN', '>')]),
        intAtom('1'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.cmpGt.byteValue));
    });

    test('compile comparison le', () {
      final code = compile(ast('comparison', [
        intAtom('1'),
        nd('comp_op', [tok('LESS_EQUAL', '<=')]),
        intAtom('2'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.cmpLe.byteValue));
    });

    test('compile comparison ge', () {
      final code = compile(ast('comparison', [
        intAtom('2'),
        nd('comp_op', [tok('GREATER_EQUAL', '>=')]),
        intAtom('1'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.cmpGe.byteValue));
    });

    test('compile comparison in', () {
      final code = compile(ast('comparison', [
        intAtom('1'),
        nd('comp_op', [tok('IN', 'in')]),
        nameAtom('xs'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.cmpIn.byteValue));
    });

    test('compile comparison not in', () {
      final code = compile(ast('comparison', [
        intAtom('1'),
        nd('comp_op', [tok('NOT', 'not'), tok('IN', 'in')]),
        nameAtom('xs'),
      ]));
      expect(code.instructions[2].opcode, equals(Op.cmpNotIn.byteValue));
    });

    test('compile comparison single passthrough', () {
      final code = compile(ast('comparison', [
        nd('atom', [tok('INT', '5')]),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions.length, equals(2)); // LOAD_CONST + HALT
    });
  });

  group('booleans', () {
    test('compile not expr', () {
      final code = compile(ast('not_expr', [
        tok('NOT', 'not'),
        nd('atom', [tok('NAME', 'True')]),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadTrue.byteValue));
      expect(code.instructions[1].opcode, equals(Op.not_.byteValue));
    });

    test('compile not expr passthrough', () {
      final code = compile(ast('not_expr', [
        nd('atom', [tok('INT', '1')]),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions.length, equals(2));
    });

    test('compile or expr short circuit', () {
      final code = compile(ast('or_expr', [
        nameAtom('a'),
        nameAtom('b'),
      ]));
      // LOAD_NAME a, JUMP_IF_TRUE_OR_POP, LOAD_NAME b, HALT
      expect(code.instructions[0].opcode, equals(Op.loadName.byteValue));
      expect(code.instructions[1].opcode, equals(Op.jumpIfTrueOrPop.byteValue));
      expect(code.instructions[2].opcode, equals(Op.loadName.byteValue));
    });

    test('compile or expr single', () {
      final code = compile(ast('or_expr', [
        nd('atom', [tok('INT', '1')]),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions.length, equals(2));
    });

    test('compile or three operands', () {
      final code = compile(ast('or_expr', [
        nameAtom('a'),
        nameAtom('b'),
        nameAtom('c'),
      ]));
      // Should have two JUMP_IF_TRUE_OR_POP instructions.
      final count = code.instructions
          .where((i) => i.opcode == Op.jumpIfTrueOrPop.byteValue)
          .length;
      expect(count, equals(2));
    });

    test('compile and expr short circuit', () {
      final code = compile(ast('and_expr', [
        nameAtom('a'),
        nameAtom('b'),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadName.byteValue));
      expect(
          code.instructions[1].opcode, equals(Op.jumpIfFalseOrPop.byteValue));
      expect(code.instructions[2].opcode, equals(Op.loadName.byteValue));
    });

    test('compile and expr single', () {
      final code = compile(ast('and_expr', [
        nd('atom', [tok('INT', '1')]),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions.length, equals(2));
    });

    test('compile and three operands', () {
      final code = compile(ast('and_expr', [
        nameAtom('a'),
        nameAtom('b'),
        nameAtom('c'),
      ]));
      final count = code.instructions
          .where((i) => i.opcode == Op.jumpIfFalseOrPop.byteValue)
          .length;
      expect(count, equals(2));
    });
  });

  group('assignment', () {
    test('compile assign simple', () {
      // assign_stmt: expression_list(x) = expression_list(42)
      final code = compile(ast('assign_stmt', [
        exprListOf(nameAtom('x')),
        nd('assign_op', [tok('EQUALS', '=')]),
        exprListOf(intAtom('42')),
      ]));
      // LOAD_CONST 42, STORE_NAME x, HALT
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions[1].opcode, equals(Op.storeName.byteValue));
      expect(code.names, equals(['x']));
    });

    test('compile assign expression stmt', () {
      // Expression statement: just an expression, discard result.
      final code = compile(ast('assign_stmt', [
        exprListOf(intAtom('42')),
      ]));
      // LOAD_CONST, POP, HALT
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions[1].opcode, equals(Op.pop.byteValue));
    });

    test('compile augmented assign', () {
      // x += 1
      final code = compile(ast('assign_stmt', [
        exprListOf(nameAtom('x')),
        nd('augmented_assign_op', [tok('PLUS_EQUALS', '+=')]),
        exprListOf(intAtom('1')),
      ]));
      // LOAD_NAME x, LOAD_CONST 1, ADD, STORE_NAME x, HALT
      expect(code.instructions[0].opcode, equals(Op.loadName.byteValue));
      expect(code.instructions[1].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions[2].opcode, equals(Op.add.byteValue));
      expect(code.instructions[3].opcode, equals(Op.storeName.byteValue));
    });
  });

  group('small statements', () {
    test('compile return with value', () {
      final code = compile(ast('return_stmt', [
        tok('RETURN', 'return'),
        nd('expression', [intAtom('42')]),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions[1].opcode, equals(Op.return_.byteValue));
    });

    test('compile return bare', () {
      final code = compile(ast('return_stmt', [
        tok('RETURN', 'return'),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadNone.byteValue));
      expect(code.instructions[1].opcode, equals(Op.return_.byteValue));
    });

    test('compile pass', () {
      final code = compile(ast('pass_stmt', [tok('PASS', 'pass')]));
      expect(code.instructions.length, equals(1)); // Just HALT
    });

    test('compile break', () {
      final code = compile(ast('break_stmt', [tok('BREAK', 'break')]));
      expect(code.instructions[0].opcode, equals(Op.jump.byteValue));
    });

    test('compile continue', () {
      final code = compile(ast('continue_stmt', [tok('CONTINUE', 'continue')]));
      expect(code.instructions[0].opcode, equals(Op.jump.byteValue));
    });
  });

  group('if statement', () {
    test('compile if simple', () {
      // if True: pass
      final code = compile(ast('if_stmt', [
        tok('IF', 'if'),
        nd('expression', [nameAtom('True')]),
        tok('COLON', ':'),
        nd('suite', [
          nd('pass_stmt', [tok('PASS', 'pass')])
        ]),
      ]));
      // LOAD_TRUE, JUMP_IF_FALSE, JUMP, HALT
      expect(code.instructions[0].opcode, equals(Op.loadTrue.byteValue));
      expect(code.instructions[1].opcode, equals(Op.jumpIfFalse.byteValue));
      expect(code.instructions[2].opcode, equals(Op.jump.byteValue));
    });

    test('compile if else', () {
      // if True: x = 1 else: x = 2
      ASTChild assign(String value) => nd('assign_stmt', [
            exprListOf(nameAtom('x')),
            nd('assign_op', [tok('EQUALS', '=')]),
            exprListOf(intAtom(value)),
          ]);
      final code = compile(ast('if_stmt', [
        tok('IF', 'if'),
        nd('expression', [nameAtom('True')]),
        tok('COLON', ':'),
        nd('suite', [assign('1')]),
        tok('ELSE', 'else'),
        tok('COLON', ':'),
        nd('suite', [assign('2')]),
      ]));
      // Should contain JUMP_IF_FALSE and JUMP.
      expect(hasOpcode(code, Op.jumpIfFalse), isTrue);
      expect(hasOpcode(code, Op.jump), isTrue);
    });
  });

  group('for loop', () {
    test('compile for loop', () {
      // for x in items: pass
      final code = compile(ast('for_stmt', [
        tok('FOR', 'for'),
        nd('loop_vars', [tok('NAME', 'x')]),
        tok('IN', 'in'),
        nd('expression', [nameAtom('items')]),
        tok('COLON', ':'),
        nd('suite', [
          nd('pass_stmt', [tok('PASS', 'pass')])
        ]),
      ]));
      // LOAD_NAME items, GET_ITER, FOR_ITER, STORE_NAME x, JUMP, HALT
      expect(code.instructions[0].opcode, equals(Op.loadName.byteValue));
      expect(code.instructions[1].opcode, equals(Op.getIter.byteValue));
      expect(code.instructions[2].opcode, equals(Op.forIter.byteValue));
      expect(code.instructions[3].opcode, equals(Op.storeName.byteValue));
    });

    test('compile for tuple unpack', () {
      // for x, y in items: pass
      final code = compile(ast('for_stmt', [
        tok('FOR', 'for'),
        nd('loop_vars', [
          tok('NAME', 'x'),
          tok('COMMA', ','),
          tok('NAME', 'y'),
        ]),
        tok('IN', 'in'),
        nd('expression', [nameAtom('items')]),
        tok('COLON', ':'),
        nd('suite', [
          nd('pass_stmt', [tok('PASS', 'pass')])
        ]),
      ]));
      expect(hasOpcode(code, Op.unpackSequence), isTrue);
    });
  });

  group('function definition', () {
    ASTNode defRoot(List<ASTChild> paramsChildren) => ast('def_stmt', [
          tok('DEF', 'def'),
          tok('NAME', 'f'),
          tok('LPAREN', '('),
          nd('parameters', paramsChildren),
          tok('RPAREN', ')'),
          tok('COLON', ':'),
          nd('suite', [
            nd('return_stmt', [
              tok('RETURN', 'return'),
              nd('expression', [nameAtom('a')]),
            ]),
          ]),
        ]);

    test('compile def stmt', () {
      // def f(a, b): return a
      final code = compile(defRoot([
        nd('parameter', [tok('NAME', 'a')]),
        tok('COMMA', ','),
        nd('parameter', [tok('NAME', 'b')]),
      ]));
      // Should have LOAD_CONST (params), LOAD_CONST (code),
      // MAKE_FUNCTION, STORE_NAME f, HALT.
      expect(hasOpcode(code, Op.makeFunction), isTrue);
      expect(hasOpcode(code, Op.storeName), isTrue);
      expect(code.names.contains('f'), isTrue);
    });

    test('compile def with default', () {
      // def f(a, b=10): return a
      final code = compile(defRoot([
        nd('parameter', [tok('NAME', 'a')]),
        tok('COMMA', ','),
        nd('parameter', [
          tok('NAME', 'b'),
          tok('EQUALS', '='),
          nd('expression', [intAtom('10')]),
        ]),
      ]));
      expect(hasOpcode(code, Op.makeFunction), isTrue);
      // Should have a default value (LOAD_CONST 10) before MAKE_FUNCTION.
      final makeFnIdx = code.instructions
          .indexWhere((i) => i.opcode == Op.makeFunction.byteValue);
      // The LOAD_CONST for the default should be before MAKE_FUNCTION.
      final loadConstCount = code.instructions
          .take(makeFnIdx)
          .where((i) => i.opcode == Op.loadConst.byteValue)
          .length;
      expect(loadConstCount, greaterThanOrEqualTo(3));
    });
  });

  group('expression lists', () {
    test('compile expression list single', () {
      final code = compile(ast('expression_list', [
        nd('expression', [intAtom('42')]),
      ]));
      // Just LOAD_CONST + HALT, no BUILD_TUPLE.
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions[1].opcode, equals(Op.halt.byteValue));
    });

    test('compile expression list tuple', () {
      final code = compile(ast('expression_list', [
        nd('expression', [intAtom('1')]),
        tok('COMMA', ','),
        nd('expression', [intAtom('2')]),
      ]));
      expect(hasOpcode(code, Op.buildTuple), isTrue);
    });

    test('compile expression list trailing comma', () {
      final code = compile(ast('expression_list', [
        nd('expression', [intAtom('1')]),
        tok('COMMA', ','),
      ]));
      expect(hasOpcode(code, Op.buildTuple), isTrue);
    });

    test('compile expression single', () {
      final code = compile(ast('expression', [
        nd('atom', [tok('INT', '7')]),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions.length, equals(2));
    });

    test('compile ternary expression', () {
      // 1 if True else 2
      final code = compile(ast('expression', [
        nd('or_expr', [intAtom('1')]),
        tok('IF', 'if'),
        nd('or_expr', [nameAtom('True')]),
        tok('ELSE', 'else'),
        nd('expression', [intAtom('2')]),
      ]));
      expect(hasOpcode(code, Op.jumpIfFalse), isTrue);
    });

    test('compile power single', () {
      final code = compile(ast('power', [
        nd('atom', [tok('INT', '5')]),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions.length, equals(2));
    });
  });

  group('collections', () {
    test('compile list empty', () {
      final code = compile(ast('list_expr', [
        tok('LBRACKET', '['),
        tok('RBRACKET', ']'),
      ]));
      expect(code.instructions[0].opcode, equals(Op.buildList.byteValue));
      expect(indexOperand(code, 0), equals(0));
    });

    test('compile list literal', () {
      final code = compile(ast('list_expr', [
        tok('LBRACKET', '['),
        nd('list_body', [
          nd('expression', [intAtom('1')]),
          tok('COMMA', ','),
          nd('expression', [intAtom('2')]),
        ]),
        tok('RBRACKET', ']'),
      ]));
      expect(hasOpcode(code, Op.buildList), isTrue);
    });

    test('compile list comprehension', () {
      // [x for x in items]
      final code = compile(ast('list_expr', [
        tok('LBRACKET', '['),
        nd('list_body', [
          nd('expression', [nameAtom('x')]),
          nd('comp_clause', [
            nd('comp_for', [
              tok('FOR', 'for'),
              nd('loop_vars', [tok('NAME', 'x')]),
              tok('IN', 'in'),
              nd('expression', [nameAtom('items')]),
            ]),
          ]),
        ]),
        tok('RBRACKET', ']'),
      ]));
      // Should have BUILD_LIST 0, GET_ITER, FOR_ITER, LIST_APPEND.
      expect(hasOpcode(code, Op.buildList), isTrue);
      expect(hasOpcode(code, Op.getIter), isTrue);
      expect(hasOpcode(code, Op.listAppend), isTrue);
    });

    test('compile dict empty', () {
      final code = compile(ast('dict_expr', [
        tok('LBRACE', '{'),
        tok('RBRACE', '}'),
      ]));
      expect(code.instructions[0].opcode, equals(Op.buildDict.byteValue));
    });

    test('compile dict literal', () {
      final code = compile(ast('dict_expr', [
        tok('LBRACE', '{'),
        nd('dict_body', [
          nd('dict_entry', [
            nd('expression', [
              nd('atom', [tok('STRING', '"a"')])
            ]),
            tok('COLON', ':'),
            nd('expression', [intAtom('1')]),
          ]),
        ]),
        tok('RBRACE', '}'),
      ]));
      expect(hasOpcode(code, Op.buildDict), isTrue);
    });

    test('compile paren empty tuple', () {
      final code = compile(ast('paren_expr', [
        tok('LPAREN', '('),
        tok('RPAREN', ')'),
      ]));
      expect(code.instructions[0].opcode, equals(Op.buildTuple.byteValue));
    });

    test('compile paren just parens', () {
      // (42) -> just compile inner expression
      final code = compile(ast('paren_expr', [
        tok('LPAREN', '('),
        nd('paren_body', [
          nd('expression', [intAtom('42')]),
        ]),
        tok('RPAREN', ')'),
      ]));
      // Should be LOAD_CONST + HALT, no BUILD_TUPLE.
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions.length, equals(2));
    });

    test('compile paren tuple', () {
      // (1, 2)
      final code = compile(ast('paren_expr', [
        tok('LPAREN', '('),
        nd('paren_body', [
          nd('expression', [intAtom('1')]),
          tok('COMMA', ','),
          nd('expression', [intAtom('2')]),
        ]),
        tok('RPAREN', ')'),
      ]));
      expect(hasOpcode(code, Op.buildTuple), isTrue);
    });
  });

  group('primary and suffix', () {
    test('compile primary attr', () {
      // obj.attr
      final code = compile(ast('primary', [
        nameAtom('obj'),
        nd('suffix', [
          tok('DOT', '.'),
          tok('NAME', 'attr'),
        ]),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadName.byteValue));
      expect(code.instructions[1].opcode, equals(Op.loadAttr.byteValue));
    });

    test('compile primary call no args', () {
      // f()
      final code = compile(ast('primary', [
        nameAtom('f'),
        nd('suffix', [
          tok('LPAREN', '('),
          tok('RPAREN', ')'),
        ]),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadName.byteValue));
      expect(code.instructions[1].opcode, equals(Op.callFunction.byteValue));
      expect(indexOperand(code, 1), equals(0));
    });

    test('compile primary call with args', () {
      // f(1, 2)
      final code = compile(ast('primary', [
        nameAtom('f'),
        nd('suffix', [
          tok('LPAREN', '('),
          nd('arguments', [
            nd('argument', [
              nd('expression', [intAtom('1')]),
            ]),
            tok('COMMA', ','),
            nd('argument', [
              nd('expression', [intAtom('2')]),
            ]),
          ]),
          tok('RPAREN', ')'),
        ]),
      ]));
      // LOAD_NAME f, LOAD_CONST 1, LOAD_CONST 2, CALL_FUNCTION 2, HALT
      final callIdx = code.instructions
          .indexWhere((i) => i.opcode == Op.callFunction.byteValue);
      expect(indexOperand(code, callIdx), equals(2));
    });

    test('compile primary call with kwargs', () {
      // f(x=1)
      final code = compile(ast('primary', [
        nameAtom('f'),
        nd('suffix', [
          tok('LPAREN', '('),
          nd('arguments', [
            nd('argument', [
              tok('NAME', 'x'),
              tok('EQUALS', '='),
              nd('expression', [intAtom('1')]),
            ]),
          ]),
          tok('RPAREN', ')'),
        ]),
      ]));
      expect(hasOpcode(code, Op.callFunctionKw), isTrue);
    });

    test('compile primary subscript', () {
      // obj[0]
      final code = compile(ast('primary', [
        nameAtom('obj'),
        nd('suffix', [
          tok('LBRACKET', '['),
          nd('subscript', [
            nd('expression', [intAtom('0')]),
          ]),
          tok('RBRACKET', ']'),
        ]),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadName.byteValue));
      // Should have LOAD_CONST + LOAD_SUBSCRIPT.
      expect(hasOpcode(code, Op.loadSubscript), isTrue);
    });

    test('compile slice', () {
      // obj[1:3]
      final code = compile(ast('primary', [
        nameAtom('obj'),
        nd('suffix', [
          tok('LBRACKET', '['),
          nd('subscript', [
            nd('expression', [intAtom('1')]),
            tok('COLON', ':'),
            nd('expression', [intAtom('3')]),
          ]),
          tok('RBRACKET', ']'),
        ]),
      ]));
      expect(hasOpcode(code, Op.loadSlice), isTrue);
    });
  });

  group('load statement', () {
    test('compile load stmt', () {
      // load("module.star", "symbol")
      final code = compile(ast('load_stmt', [
        tok('LOAD', 'load'),
        tok('LPAREN', '('),
        tok('STRING', '"module.star"'),
        tok('COMMA', ','),
        nd('load_arg', [tok('STRING', '"symbol"')]),
        tok('RPAREN', ')'),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadModule.byteValue));
      expect(code.instructions[1].opcode, equals(Op.dup.byteValue));
      expect(code.instructions[2].opcode, equals(Op.importFrom.byteValue));
      expect(code.instructions[3].opcode, equals(Op.storeName.byteValue));
      expect(code.instructions[4].opcode, equals(Op.pop.byteValue));
    });

    test('compile load stmt alias', () {
      // load("module.star", my_sym = "symbol")
      final code = compile(ast('load_stmt', [
        tok('LOAD', 'load'),
        tok('LPAREN', '('),
        tok('STRING', '"module.star"'),
        tok('COMMA', ','),
        nd('load_arg', [
          tok('NAME', 'my_sym'),
          tok('EQUALS', '='),
          tok('STRING', '"symbol"'),
        ]),
        tok('RPAREN', ')'),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadModule.byteValue));
      expect(code.instructions[1].opcode, equals(Op.dup.byteValue));
      expect(code.instructions[2].opcode, equals(Op.importFrom.byteValue));
      expect(code.instructions[3].opcode, equals(Op.storeName.byteValue));
      // The stored name should be the alias.
      expect(code.names.contains('my_sym'), isTrue);
    });
  });

  group('lambda and factory', () {
    test('compile lambda', () {
      // lambda x: x
      final code = compile(ast('lambda_expr', [
        tok('LAMBDA', 'lambda'),
        nd('lambda_params', [
          nd('lambda_param', [tok('NAME', 'x')]),
        ]),
        tok('COLON', ':'),
        nd('expression', [nameAtom('x')]),
      ]));
      expect(hasOpcode(code, Op.makeFunction), isTrue);
    });

    test('create compiler has all rules', () {
      createStarlarkCompiler();
      // If we get here without throwing, all registrations succeeded.
    });

    test('compile no halt', () {
      final code = compileNoHalt(ast('atom', [tok('INT', '42')]));
      expect(code.instructions.length, equals(1));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
    });
  });

  group('programs', () {
    test('passthrough statement', () {
      // "statement" wrapping an assign_stmt should just compile through.
      final code = compile(ast('statement', [
        nd('assign_stmt', [
          exprListOf(intAtom('42')),
        ]),
      ]));
      // Should compile the inner assign_stmt: LOAD_CONST, POP, HALT.
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions[1].opcode, equals(Op.pop.byteValue));
    });

    test('compile program assign and load', () {
      // file { assign_stmt(x = 42) }
      final code = compile(ast('file', [
        nd('simple_stmt', [
          nd('assign_stmt', [
            exprListOf(nameAtom('x')),
            nd('assign_op', [tok('EQUALS', '=')]),
            exprListOf(intAtom('42')),
          ]),
        ]),
      ]));
      expect(code.instructions[0].opcode, equals(Op.loadConst.byteValue));
      expect(code.instructions[1].opcode, equals(Op.storeName.byteValue));
      expect(code.names.contains('x'), isTrue);
      final constant = code.constants[0];
      if (constant is! IntValue || constant.value != 42) {
        fail('Expected Int(42), got $constant');
      }
    });
  });
}
