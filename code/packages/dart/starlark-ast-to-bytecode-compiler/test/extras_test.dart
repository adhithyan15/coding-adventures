/// Coverage-closing extras: malformed-AST errors, scope-local paths,
/// string-literal edges, and untested handler arms.
library;

import 'package:coding_adventures_bytecode_compiler/bytecode_compiler.dart';
import 'package:coding_adventures_starlark_ast_to_bytecode_compiler/starlark_ast_to_bytecode_compiler.dart';
import 'package:coding_adventures_starlark_compiler/starlark_compiler.dart';
import 'package:coding_adventures_virtual_machine/virtual_machine.dart';
import 'package:test/test.dart';

ASTChild tok(String tokenType, String value) =>
    TokenChild(TokenNode(tokenType: tokenType, value: value));

ASTChild nd(String ruleName, List<ASTChild> children) =>
    NodeChild(ASTNode(ruleName: ruleName, children: children));

ASTNode ast(String ruleName, List<ASTChild> children) =>
    ASTNode(ruleName: ruleName, children: children);

CodeObject compile(ASTNode root) =>
    createStarlarkCompiler().compile(root, Op.halt.byteValue);

bool hasOpcode(CodeObject code, Op op) =>
    code.instructions.any((i) => i.opcode == op.byteValue);

int countOpcode(CodeObject code, Op op) =>
    code.instructions.where((i) => i.opcode == op.byteValue).length;

ASTChild intAtom(String value) => nd('atom', [tok('INT', value)]);

ASTChild nameAtom(String value) => nd('atom', [tok('NAME', value)]);

void main() {
  group('malformed ast errors', () {
    test('for without loop vars', () {
      final root = ast('for_stmt', [
        tok('IN', 'in'),
        nd('expression', [nameAtom('items')]),
        nd('suite', []),
      ]);
      expect(
          () => compile(root),
          throwsA(isA<StateError>().having((e) => e.message, 'message',
              equals('for-loop must have loop_vars'))));
    });

    test('for without iterable', () {
      final root = ast('for_stmt', [
        nd('loop_vars', [tok('NAME', 'x')]),
        nd('suite', []),
      ]);
      expect(
          () => compile(root),
          throwsA(isA<StateError>().having((e) => e.message, 'message',
              equals('for-loop must have iterable'))));
    });

    test('for without suite', () {
      final root = ast('for_stmt', [
        nd('loop_vars', [tok('NAME', 'x')]),
        tok('IN', 'in'),
        nd('expression', [nameAtom('items')]),
      ]);
      expect(
          () => compile(root),
          throwsA(isA<StateError>().having((e) => e.message, 'message',
              equals('for-loop must have suite'))));
    });

    test('def without name', () {
      final root = ast('def_stmt', [
        nd('suite', []),
      ]);
      expect(
          () => compile(root),
          throwsA(isA<StateError>().having(
              (e) => e.message, 'message', equals('def must have a name'))));
    });

    test('def without suite', () {
      final root = ast('def_stmt', [
        tok('NAME', 'f'),
      ]);
      expect(
          () => compile(root),
          throwsA(isA<StateError>().having(
              (e) => e.message, 'message', equals('def must have a suite'))));
    });

    test('lambda without body', () {
      final root = ast('lambda_expr', [
        nd('lambda_params', []),
      ]);
      expect(
          () => compile(root),
          throwsA(isA<StateError>().having((e) => e.message, 'message',
              equals('lambda must have a body expression'))));
    });

    test('dict comprehension without entry', () {
      final root = ast('dict_expr', [
        nd('dict_body', [
          nd('comp_clause', [
            nd('comp_for', [
              tok('FOR', 'for'),
              nd('loop_vars', [tok('NAME', 'x')]),
              tok('IN', 'in'),
              nd('expression', [nameAtom('items')]),
            ]),
          ]),
        ]),
      ]);
      expect(
          () => compile(root),
          throwsA(isA<StateError>().having((e) => e.message, 'message',
              equals('dict comprehension needs dict_entry'))));
    });
  });

  group('scope local paths', () {
    ASTNode defWith(ASTChild bodyStmt) => ast('def_stmt', [
          tok('DEF', 'def'),
          tok('NAME', 'f'),
          tok('LPAREN', '('),
          nd('parameters', [
            nd('parameter', [tok('NAME', 'x')]),
          ]),
          tok('RPAREN', ')'),
          tok('COLON', ':'),
          nd('suite', [bodyStmt]),
        ]);

    test('assign to param stores local', () {
      // The body CodeObject is a constant; find it and check for
      // STORE_LOCAL.
      final code = compile(defWith(nd('assign_stmt', [
        nd('expression_list', [
          nd('expression', [nameAtom('x')])
        ]),
        nd('assign_op', [tok('EQUALS', '=')]),
        nd('expression_list', [
          nd('expression', [intAtom('1')])
        ]),
      ])));
      final body = code.constants.whereType<CodeValue>().single.code;
      expect(body.instructions.any((i) => i.opcode == Op.storeLocal.byteValue),
          isTrue);
    });

    test('augmented assign to param loads and stores local', () {
      final code = compile(defWith(nd('assign_stmt', [
        nd('expression_list', [
          nd('expression', [nameAtom('x')])
        ]),
        nd('augmented_assign_op', [tok('PLUS_EQUALS', '+=')]),
        nd('expression_list', [
          nd('expression', [intAtom('1')])
        ]),
      ])));
      final body = code.constants.whereType<CodeValue>().single.code;
      expect(body.instructions.any((i) => i.opcode == Op.loadLocal.byteValue),
          isTrue);
      expect(body.instructions.any((i) => i.opcode == Op.storeLocal.byteValue),
          isTrue);
    });

    test('loop vars over param store local', () {
      final code = compile(defWith(nd('for_stmt', [
        tok('FOR', 'for'),
        nd('loop_vars', [tok('NAME', 'x')]),
        tok('IN', 'in'),
        nd('expression', [nameAtom('items')]),
        tok('COLON', ':'),
        nd('suite', [
          nd('pass_stmt', [tok('PASS', 'pass')])
        ]),
      ])));
      final body = code.constants.whereType<CodeValue>().single.code;
      expect(body.instructions.any((i) => i.opcode == Op.storeLocal.byteValue),
          isTrue);
    });
  });

  group('string and number edges', () {
    test('more escapes', () {
      for (final pair in [
        (r'"a\rb"', 'a\rb'),
        (r'"a\0b"', 'a\x00b'),
        (r'"a\qb"', r'a\qb'),
        (r'"a\"b"', 'a"b'),
        (r"'a\'b'", "a'b"),
      ]) {
        final code = compile(ast('atom', [tok('STRING', pair.$1)]));
        final constant = code.constants[0];
        if (constant is! StrValue || constant.value != pair.$2) {
          fail('For ${pair.$1}: expected ${pair.$2}, got $constant');
        }
      }
    });

    test('trailing backslash is literal', () {
      // Inner `a\` ends with a lone backslash (no pair to consume).
      final code = compile(ast('atom', [tok('STRING', '"a\\"')]));
      final constant = code.constants[0];
      if (constant is! StrValue || constant.value != r'a\') {
        fail('Expected trailing backslash, got $constant');
      }
    });

    test('triple single quotes', () {
      final code = compile(ast('atom', [tok('STRING', "'''sq'''")]));
      final constant = code.constants[0];
      if (constant is! StrValue || constant.value != 'sq') {
        fail('Expected sq, got $constant');
      }
    });

    test('unquoted string passes through', () {
      final code = compile(ast('atom', [tok('STRING', 'bare')]));
      final constant = code.constants[0];
      if (constant is! StrValue || constant.value != 'bare') {
        fail('Expected bare, got $constant');
      }
    });

    test('non-ascii bytes become latin-1 chars', () {
      // Byte-wise like the reference: é (C3 A9) -> U+00C3 U+00A9.
      final code = compile(ast('atom', [tok('STRING', '"é"')]));
      final constant = code.constants[0];
      if (constant is! StrValue || constant.value != 'Ã©') {
        fail('Expected latin-1 expansion, got $constant');
      }
    });

    test('unparseable numbers fall back', () {
      final ints = compile(ast('atom', [tok('INT', 'xx')]));
      final intConstant = ints.constants[0];
      if (intConstant is! IntValue || intConstant.value != 0) {
        fail('Expected Int(0), got $intConstant');
      }
      final floats = compile(ast('atom', [tok('FLOAT', 'xx')]));
      final floatConstant = floats.constants[0];
      if (floatConstant is! FloatValue || floatConstant.value != 0.0) {
        fail('Expected Float(0.0), got $floatConstant');
      }
    });
  });

  group('untested arms', () {
    test('suffix dot without name emits nothing', () {
      final code = compile(ast('primary', [
        nameAtom('obj'),
        nd('suffix', [tok('DOT', '.')]),
      ]));
      // LOAD_NAME + HALT only.
      expect(code.instructions.length, equals(2));
    });

    test('suffix bracket with bare expression', () {
      final code = compile(ast('primary', [
        nameAtom('obj'),
        nd('suffix', [
          tok('LBRACKET', '['),
          nd('expression', [intAtom('0')]),
          tok('RBRACKET', ']'),
        ]),
      ]));
      expect(hasOpcode(code, Op.loadSubscript), isTrue);
    });

    test('atom unknown token emits nothing', () {
      final code = compile(ast('atom', [tok('WEIRD', '?!')]));
      expect(code.instructions.length, equals(1)); // Just HALT.
    });

    test('atom mixed children compile nodes', () {
      final code = compile(ast('atom', [
        tok('STRING', '"s"'),
        intAtom('1'),
      ]));
      // Not all strings: node children compiled, token skipped.
      expect(countOpcode(code, Op.loadConst), equals(1));
      final constant = code.constants[0];
      if (constant is! IntValue || constant.value != 1) {
        fail('Expected Int(1), got $constant');
      }
    });

    test('binary op trailing operator', () {
      final code = compile(ast('arith', [
        intAtom('1'),
        tok('PLUS', '+'),
      ]));
      expect(code.instructions.length, equals(2)); // LOAD + HALT.
    });

    test('binary op unknown operator', () {
      final code = compile(ast('arith', [
        intAtom('1'),
        tok('QMARK', '?!'),
        intAtom('2'),
      ]));
      // Both operands compiled, no ADD.
      expect(countOpcode(code, Op.loadConst), equals(2));
      expect(hasOpcode(code, Op.add), isFalse);
    });

    test('binary op node in operator position', () {
      final code = compile(ast('arith', [
        intAtom('1'),
        intAtom('2'),
      ]));
      expect(countOpcode(code, Op.loadConst), equals(2));
    });

    test('comparison unknown operator', () {
      final code = compile(ast('comparison', [
        intAtom('1'),
        nd('comp_op', [tok('WEIRD', '?!')]),
        intAtom('2'),
      ]));
      expect(countOpcode(code, Op.loadConst), equals(2));
      expect(code.instructions.length, equals(3)); // no CMP emitted.
    });

    test('factor two nodes compiles first', () {
      final code = compile(ast('factor', [
        intAtom('1'),
        intAtom('2'),
      ]));
      expect(countOpcode(code, Op.loadConst), equals(1));
    });

    test('expression two children compiles first', () {
      final code = compile(ast('expression', [
        intAtom('1'),
        intAtom('2'),
      ]));
      expect(countOpcode(code, Op.loadConst), equals(1));
    });

    test('expression list empty builds empty tuple', () {
      final code = compile(ast('expression_list', []));
      expect(hasOpcode(code, Op.buildTuple), isTrue);
      final tupleIdx = code.instructions
          .indexWhere((i) => i.opcode == Op.buildTuple.byteValue);
      final operand = code.instructions[tupleIdx].operand;
      expect(operand, equals(const IndexOperand(0)));
    });

    test('assign without op node stores', () {
      final code = compile(ast('assign_stmt', [
        nd('expression_list', [
          nd('expression', [nameAtom('x')])
        ]),
        nd('expression_list', [
          nd('expression', [intAtom('1')])
        ]),
      ]));
      expect(hasOpcode(code, Op.storeName), isTrue);
    });

    test('augmented assign unknown op skips arith', () {
      final code = compile(ast('assign_stmt', [
        nd('expression_list', [
          nd('expression', [nameAtom('x')])
        ]),
        nd('augmented_assign_op', [tok('AT_EQUALS', '@=')]),
        nd('expression_list', [
          nd('expression', [intAtom('1')])
        ]),
      ]));
      // Load + const + store, but no arithmetic op.
      expect(hasOpcode(code, Op.loadName), isTrue);
      expect(hasOpcode(code, Op.storeName), isTrue);
      expect(code.instructions.length, equals(4));
    });

    test('augmented assign without token emits nothing', () {
      final code = compile(ast('assign_stmt', [
        nd('expression_list', [
          nd('expression', [nameAtom('x')])
        ]),
        nd('augmented_assign_op', []),
        nd('expression_list', [
          nd('expression', [intAtom('1')])
        ]),
      ]));
      expect(code.instructions.length, equals(1)); // Just HALT.
    });

    test('load without module emits nothing', () {
      final code = compile(ast('load_stmt', [
        tok('LOAD', 'load'),
        nd('load_arg', [tok('STRING', '"s"')]),
      ]));
      expect(code.instructions.length, equals(1)); // Just HALT.
    });

    test('load alias without name emits nothing', () {
      final code = compile(ast('load_stmt', [
        tok('STRING', '"m"'),
        nd('load_arg', [
          tok('EQUALS', '='),
          tok('STRING', '"s"'),
        ]),
      ]));
      // LOAD_MODULE + POP only.
      expect(countOpcode(code, Op.loadModule), equals(1));
      expect(hasOpcode(code, Op.importFrom), isFalse);
    });

    test('return compiles first of two', () {
      final code = compile(ast('return_stmt', [
        nd('expression', [intAtom('1')]),
        nd('expression', [intAtom('2')]),
      ]));
      expect(countOpcode(code, Op.loadConst), equals(1));
    });

    test('not with token but no child emits bare not', () {
      final code = compile(ast('not_expr', [
        tok('NOT', 'not'),
      ]));
      expect(code.instructions[0].opcode, equals(Op.not_.byteValue));
    });

    test('def without parameters node', () {
      final code = compile(ast('def_stmt', [
        tok('NAME', 'f'),
        nd('suite', [
          nd('pass_stmt', [tok('PASS', 'pass')])
        ]),
      ]));
      expect(hasOpcode(code, Op.makeFunction), isTrue);
      final constant =
          code.constants.whereType<StrValue>().firstWhere((c) => c.value == '');
      expect(constant.value, equals(''));
    });

    test('def varargs and kwargs flags', () {
      final code = compile(ast('def_stmt', [
        tok('NAME', 'f'),
        nd('parameters', [
          nd('parameter', [
            tok('STAR', '*'),
            tok('NAME', 'a'),
          ]),
          nd('parameter', [
            tok('STAR_STAR', '**'),
            tok('NAME', 'k'),
          ]),
        ]),
        nd('suite', [
          nd('pass_stmt', [tok('PASS', 'pass')])
        ]),
      ]));
      final makeIdx = code.instructions
          .indexWhere((i) => i.opcode == Op.makeFunction.byteValue);
      final operand = code.instructions[makeIdx].operand;
      // 0x08 params | 0x02 varargs | 0x04 kwargs.
      expect(operand, equals(const IndexOperand(0x0E)));
      expect(code.constants.whereType<StrValue>().any((c) => c.value == 'a,k'),
          isTrue);
    });

    test('def parameter without name uses empty', () {
      final code = compile(ast('def_stmt', [
        tok('NAME', 'f'),
        nd('parameters', [
          nd('parameter', [tok('STAR', '*')]),
          nd('parameter', [tok('EQUALS', '=')]),
          nd('parameter', []),
        ]),
        nd('suite', [
          nd('pass_stmt', [tok('PASS', 'pass')])
        ]),
      ]));
      expect(hasOpcode(code, Op.makeFunction), isTrue);
    });

    test('lambda without params and with default', () {
      final plain = compile(ast('lambda_expr', [
        nd('expression', [intAtom('1')]),
      ]));
      expect(hasOpcode(plain, Op.makeFunction), isTrue);
      final withDefault = compile(ast('lambda_expr', [
        nd('lambda_params', [
          nd('lambda_param', [
            tok('NAME', 'x'),
            tok('EQUALS', '='),
            nd('expression', [intAtom('1')]),
          ]),
        ]),
        nd('expression', [nameAtom('x')]),
      ]));
      final makeIdx = withDefault.instructions
          .indexWhere((i) => i.opcode == Op.makeFunction.byteValue);
      expect(withDefault.instructions[makeIdx].operand,
          equals(const IndexOperand(0x01)));
    });

    test('lambda star params', () {
      final code = compile(ast('lambda_expr', [
        nd('lambda_params', [
          nd('lambda_param', [
            tok('STAR', '*'),
            tok('NAME', 'a'),
          ]),
          nd('lambda_param', [
            tok('STAR_STAR', '**'),
            tok('NAME', 'k'),
          ]),
          nd('lambda_param', [tok('STAR', '*')]),
          nd('lambda_param', []),
        ]),
        nd('expression', [intAtom('1')]),
      ]));
      expect(hasOpcode(code, Op.makeFunction), isTrue);
    });

    test('comprehension with if', () {
      final code = compile(ast('list_expr', [
        nd('list_body', [
          nd('expression', [nameAtom('x')]),
          nd('comp_clause', [
            nd('comp_for', [
              tok('FOR', 'for'),
              nd('loop_vars', [tok('NAME', 'x')]),
              tok('IN', 'in'),
              nd('expression', [nameAtom('items')]),
            ]),
            nd('comp_if', [
              nd('expression', [nameAtom('y')]),
            ]),
          ]),
        ]),
      ]));
      expect(hasOpcode(code, Op.jumpIfFalse), isTrue);
      expect(hasOpcode(code, Op.listAppend), isTrue);
    });

    test('comprehension bare if recurses', () {
      final code = compile(ast('list_expr', [
        nd('list_body', [
          nd('expression', [nameAtom('x')]),
          nd('comp_clause', [
            nd('comp_for', [
              tok('FOR', 'for'),
              nd('loop_vars', [tok('NAME', 'x')]),
              tok('IN', 'in'),
              nd('expression', [nameAtom('items')]),
            ]),
            nd('comp_if', []),
          ]),
        ]),
      ]));
      expect(hasOpcode(code, Op.listAppend), isTrue);
    });

    test('nested comprehension fors', () {
      final code = compile(ast('list_expr', [
        nd('list_body', [
          nd('expression', [nameAtom('x')]),
          nd('comp_clause', [
            nd('comp_for', [
              tok('FOR', 'for'),
              nd('loop_vars', [tok('NAME', 'x')]),
              tok('IN', 'in'),
              nd('expression', [nameAtom('a')]),
            ]),
            nd('comp_for', [
              tok('FOR', 'for'),
              nd('loop_vars', [tok('NAME', 'y')]),
              tok('IN', 'in'),
              nd('expression', [nameAtom('b')]),
            ]),
          ]),
        ]),
      ]));
      expect(countOpcode(code, Op.forIter), equals(2));
    });

    test('comp clause without for emits nothing', () {
      final code = compile(ast('list_expr', [
        nd('list_body', [
          nd('expression', [nameAtom('x')]),
          nd('comp_clause', [
            nd('comp_if', [
              nd('expression', [nameAtom('y')]),
            ]),
          ]),
        ]),
      ]));
      // BUILD_LIST 0 + HALT only.
      expect(code.instructions.length, equals(2));
    });

    test('comp for without iterable emits nothing', () {
      final code = compile(ast('list_expr', [
        nd('list_body', [
          nd('expression', [nameAtom('x')]),
          nd('comp_clause', [
            nd('comp_for', [
              nd('loop_vars', [tok('NAME', 'x')]),
            ]),
          ]),
        ]),
      ]));
      expect(code.instructions.length, equals(2));
    });

    test('dict comprehension', () {
      final code = compile(ast('dict_expr', [
        nd('dict_body', [
          nd('dict_entry', [
            nd('expression', [nameAtom('k')]),
            nd('expression', [nameAtom('v')]),
          ]),
          nd('comp_clause', [
            nd('comp_for', [
              tok('FOR', 'for'),
              nd('loop_vars', [tok('NAME', 'x')]),
              tok('IN', 'in'),
              nd('expression', [nameAtom('items')]),
            ]),
          ]),
        ]),
      ]));
      expect(hasOpcode(code, Op.dictSet), isTrue);
    });

    test('dict entry short emits nothing', () {
      final code = compile(ast('dict_expr', [
        nd('dict_body', [
          nd('dict_entry', [
            nd('expression', [nameAtom('k')]),
          ]),
        ]),
      ]));
      // BUILD_DICT 1 only (+ HALT).
      expect(code.instructions.length, equals(2));
    });

    test('paren comprehension', () {
      final code = compile(ast('paren_expr', [
        nd('paren_body', [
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
      ]));
      expect(hasOpcode(code, Op.listAppend), isTrue);
    });

    test('slice edges', () {
      // obj[:] -> all missing, flags 0.
      final bare = compile(ast('primary', [
        nameAtom('obj'),
        nd('suffix', [
          tok('LBRACKET', '['),
          nd('subscript', [tok('COLON', ':')]),
          tok('RBRACKET', ']'),
        ]),
      ]));
      final bareIdx = bare.instructions
          .indexWhere((i) => i.opcode == Op.loadSlice.byteValue);
      expect(bare.instructions[bareIdx].operand, equals(const IndexOperand(0)));
      // obj[1::2] -> start + step, flags 0b101.
      final stepped = compile(ast('primary', [
        nameAtom('obj'),
        nd('suffix', [
          tok('LBRACKET', '['),
          nd('subscript', [
            nd('expression', [intAtom('1')]),
            tok('COLON', ':'),
            tok('COLON', ':'),
            nd('expression', [intAtom('2')]),
          ]),
          tok('RBRACKET', ']'),
        ]),
      ]));
      final steppedIdx = stepped.instructions
          .indexWhere((i) => i.opcode == Op.loadSlice.byteValue);
      expect(stepped.instructions[steppedIdx].operand,
          equals(const IndexOperand(5)));
    });

    test('subscript empty emits nothing', () {
      final code = compile(ast('primary', [
        nameAtom('obj'),
        nd('suffix', [
          tok('LBRACKET', '['),
          nd('subscript', []),
          tok('RBRACKET', ']'),
        ]),
      ]));
      expect(hasOpcode(code, Op.loadSubscript), isFalse);
    });

    test('star and kwarg-less arguments', () {
      ASTNode callWith(List<ASTChild> argChildren) => ast('primary', [
            nameAtom('f'),
            nd('suffix', [
              tok('LPAREN', '('),
              nd('arguments', argChildren),
              tok('RPAREN', ')'),
            ]),
          ]);
      final star = compile(callWith([
        nd('argument', [
          tok('STAR', '*'),
          nd('expression', [nameAtom('xs')]),
        ]),
      ]));
      expect(hasOpcode(star, Op.callFunction), isTrue);
      expect(hasOpcode(star, Op.callFunctionKw), isFalse);
      final starStar = compile(callWith([
        nd('argument', [
          tok('STAR_STAR', '**'),
          nd('expression', [nameAtom('kw')]),
        ]),
      ]));
      expect(hasOpcode(starStar, Op.callFunction), isTrue);
      // '=' with no NAME: treated as positional (name null).
      final nameless = compile(callWith([
        nd('argument', [
          tok('EQUALS', '='),
          nd('expression', [intAtom('1')]),
        ]),
      ]));
      expect(hasOpcode(nameless, Op.callFunction), isTrue);
      expect(hasOpcode(nameless, Op.callFunctionKw), isFalse);
      // Bare token argument: argc counts it, nothing compiled.
      final tokenArg = compile(callWith([
        nd('argument', [tok('INT', '5')]),
      ]));
      final callIdx = tokenArg.instructions
          .indexWhere((i) => i.opcode == Op.callFunction.byteValue);
      final operand = tokenArg.instructions[callIdx].operand;
      expect(operand, equals(const IndexOperand(1)));
      expect(countOpcode(tokenArg, Op.loadConst), equals(0));
    });

    test('augmented assign complex target compiles as expression', () {
      // obj.attr += 1: the target is not a simple name, so the load
      // compiles the whole target expression instead.
      final code = compile(ast('assign_stmt', [
        nd('expression_list', [
          nd('expression', [
            nd('primary', [
              nameAtom('obj'),
              nd('suffix', [
                tok('DOT', '.'),
                tok('NAME', 'attr'),
              ]),
            ]),
          ]),
        ]),
        nd('augmented_assign_op', [tok('PLUS_EQUALS', '+=')]),
        nd('expression_list', [
          nd('expression', [intAtom('1')]),
        ]),
      ]));
      // LOAD_NAME obj, LOAD_ATTR, LOAD_CONST 1, ADD, and no store
      // (complex stores are unimplemented, like the reference).
      expect(hasOpcode(code, Op.loadAttr), isTrue);
      expect(hasOpcode(code, Op.add), isTrue);
      expect(hasOpcode(code, Op.storeName), isFalse);
    });

    test('atom wrapping collection compiles through', () {
      final code = compile(ast('atom', [
        nd('list_expr', [
          tok('LBRACKET', '['),
          tok('RBRACKET', ']'),
        ]),
      ]));
      expect(hasOpcode(code, Op.buildList), isTrue);
    });

    test('loop vars without names store nothing', () {
      final code = compile(ast('for_stmt', [
        tok('FOR', 'for'),
        nd('loop_vars', [tok('COMMA', ',')]),
        tok('IN', 'in'),
        nd('expression', [nameAtom('items')]),
        tok('COLON', ':'),
        nd('suite', [
          nd('pass_stmt', [tok('PASS', 'pass')])
        ]),
      ]));
      expect(hasOpcode(code, Op.storeName), isFalse);
      expect(hasOpcode(code, Op.forIter), isTrue);
    });
  });
}
