/// Mirror of the reference `lisp-compiler` test module.
library;

import 'package:coding_adventures_lisp_compiler/lisp_compiler.dart';
import 'package:coding_adventures_lisp_parser/lisp_parser.dart';
import 'package:test/test.dart';

List<LispOp> opcodes(String source) =>
    [for (final i in compile(source).instructions) i.opcode];

void main() {
  group('atoms', () {
    test('test_number_literal', () {
      final code = compile('42');
      expect(code.constants, contains(const ValueInteger(42)));
      expect(opcodes('42'), contains(LispOp.loadConst));
    });

    test('test_negative_number', () {
      final code = compile('-7');
      expect(code.constants, contains(const ValueInteger(-7)));
    });

    test('test_nil_literal', () {
      expect(opcodes('nil'), contains(LispOp.loadNil));
    });

    test('test_t_literal', () {
      expect(opcodes('t'), contains(LispOp.loadTrue));
    });

    test('test_symbol_becomes_load_name', () {
      final code = compile('x');
      expect(code.names, contains('x'));
      expect(opcodes('x'), contains(LispOp.loadName));
    });

    test('test_string_literal', () {
      final code = compile('"hello"');
      expect(code.constants, contains(const ValueString('hello')));
    });
  });

  group('arithmetic', () {
    test('test_add', () {
      final ops = opcodes('(+ 1 2)');
      expect(ops, contains(LispOp.loadConst));
      expect(ops, contains(LispOp.add));
    });

    test('test_subtract', () {
      expect(opcodes('(- 5 3)'), contains(LispOp.sub));
    });

    test('test_multiply', () {
      expect(opcodes('(* 4 5)'), contains(LispOp.mul));
    });

    test('test_divide', () {
      expect(opcodes('(/ 10 2)'), contains(LispOp.div));
    });

    test('test_nested_arithmetic', () {
      final ops = opcodes('(+ (* 2 3) 4)');
      expect(ops, contains(LispOp.mul));
      expect(ops, contains(LispOp.add));
    });

    test('test_arithmetic_constants', () {
      final code = compile('(+ 1 2)');
      expect(code.constants, contains(const ValueInteger(1)));
      expect(code.constants, contains(const ValueInteger(2)));
    });
  });

  group('comparison', () {
    test('test_eq', () {
      expect(opcodes('(eq 1 2)'), contains(LispOp.cmpEq));
    });

    test('test_less_than', () {
      expect(opcodes('(< 1 2)'), contains(LispOp.cmpLt));
    });

    test('test_greater_than', () {
      expect(opcodes('(> 3 2)'), contains(LispOp.cmpGt));
    });

    test('test_equals_sign', () {
      expect(opcodes('(= 1 1)'), contains(LispOp.cmpEq));
    });
  });

  group('define', () {
    test('test_define_number', () {
      final code = compile('(define x 42)');
      expect(code.names, contains('x'));
      expect(code.constants, contains(const ValueInteger(42)));
      expect(opcodes('(define x 42)'), contains(LispOp.storeName));
    });

    test('test_define_pushes_nil', () {
      expect(opcodes('(define x 42)'), contains(LispOp.loadNil));
    });
  });

  group('cons', () {
    test('test_cons', () {
      expect(opcodes('(cons 1 2)'), contains(LispOp.cons));
    });

    test('test_car', () {
      expect(opcodes('(car x)'), contains(LispOp.car));
    });

    test('test_cdr', () {
      expect(opcodes('(cdr x)'), contains(LispOp.cdr));
    });
  });

  group('predicates', () {
    test('test_atom', () {
      expect(opcodes('(atom x)'), contains(LispOp.isAtom));
    });

    test('test_is_nil', () {
      expect(opcodes('(is-nil x)'), contains(LispOp.isNil));
    });
  });

  group('quote', () {
    test('test_quote_number', () {
      expect(opcodes('(quote 42)'), contains(LispOp.loadConst));
    });

    test('test_quote_symbol', () {
      final code = compile('(quote foo)');
      expect(code.constants, contains(const ValueString('foo')));
      expect(opcodes('(quote foo)'), contains(LispOp.makeSymbol));
    });

    test('test_quote_nil', () {
      expect(opcodes('(quote nil)'), contains(LispOp.loadNil));
    });

    test('test_quote_list', () {
      final ops = opcodes('(quote (1 2 3))');
      expect(ops, contains(LispOp.loadNil));
      expect(ops.where((op) => op == LispOp.cons).length, 3);
    });

    test('test_quote_empty_list', () {
      expect(opcodes('(quote ())'), contains(LispOp.loadNil));
    });

    test('test_shorthand_quote', () {
      expect(opcodes("'foo"), contains(LispOp.makeSymbol));
    });

    test('test_shorthand_quote_list', () {
      final ops = opcodes("'(1 2)");
      expect(ops.where((op) => op == LispOp.cons).length, 2);
    });
  });

  group('cond', () {
    test('test_cond_emits_jumps', () {
      final ops = opcodes('(cond ((eq 1 1) 42) (t 0))');
      expect(ops, contains(LispOp.jumpIfFalse));
      expect(ops, contains(LispOp.jump));
    });

    test('test_cond_with_else', () {
      final code = compile('(cond (t 42))');
      final ops = [for (final i in code.instructions) i.opcode];
      expect(ops, contains(LispOp.loadConst));
    });
  });

  group('lambda', () {
    test('test_lambda_emits_make_closure', () {
      final ops = opcodes('(lambda (x) x)');
      expect(ops, contains(LispOp.loadConst));
      expect(ops, contains(LispOp.makeClosure));
    });

    test('test_lambda_body_is_code_object', () {
      final code = compile('(lambda (x) x)');
      final bodies = code.constants.whereType<ValueCode>().toList();
      expect(bodies.length, 1);
    });

    test('test_lambda_body_uses_load_local', () {
      final code = compile('(lambda (x) x)');
      final body = code.constants.whereType<ValueCode>().single.code;
      final bodyOps = [for (final i in body.instructions) i.opcode];
      expect(bodyOps, contains(LispOp.loadLocal));
    });

    test('test_lambda_body_has_return', () {
      final code = compile('(lambda (x) x)');
      final body = code.constants.whereType<ValueCode>().single.code;
      final bodyOps = [for (final i in body.instructions) i.opcode];
      expect(bodyOps, contains(LispOp.ret));
    });

    test('test_lambda_param_count', () {
      final code = compile('(lambda (a b c) a)');
      final makeClosure = code.instructions
          .where((i) => i.opcode == LispOp.makeClosure)
          .toList();
      expect(makeClosure.length, 1);
      expect(makeClosure[0].operand, 3);
    });
  });

  group('calls', () {
    test('test_simple_call', () {
      expect(opcodes('(f 1 2)'), contains(LispOp.callFunction));
    });

    test('test_call_arg_count', () {
      final code = compile('(f 1 2 3)');
      final call = code.instructions
          .where((i) => i.opcode == LispOp.callFunction)
          .toList();
      expect(call.length, 1);
      expect(call[0].operand, 3);
    });
  });

  group('tail calls', () {
    CodeObject lambdaBody(String src) {
      final code = compile(src);
      return code.constants.whereType<ValueCode>().single.code;
    }

    List<LispOp> bodyOps(CodeObject body) =>
        [for (final i in body.instructions) i.opcode];

    test('test_tail_call_in_lambda_body', () {
      final ops = bodyOps(lambdaBody('(lambda (n) (f n))'));
      expect(ops, contains(LispOp.tailCall));
      expect(ops, isNot(contains(LispOp.callFunction)));
    });

    test('test_no_tail_call_at_top_level', () {
      final ops = opcodes('(f 1)');
      expect(ops, contains(LispOp.callFunction));
      expect(ops, isNot(contains(LispOp.tailCall)));
    });

    test('test_no_tail_call_in_args', () {
      final ops = bodyOps(lambdaBody('(lambda (n) (g (f n)))'));
      expect(ops, contains(LispOp.tailCall));
      expect(ops, contains(LispOp.callFunction));
    });

    test('test_tail_call_in_cond_branch', () {
      final ops =
          bodyOps(lambdaBody('(lambda (n) (cond ((eq n 0) 1) (t (f n))))'));
      expect(ops, contains(LispOp.tailCall));
    });
  });

  group('programs', () {
    test('test_multiple_expressions', () {
      final ops = opcodes('1 2 3');
      expect(ops.where((op) => op == LispOp.pop).length, 2);
    });

    test('test_define_then_use', () {
      final code = compile('(define x 5) x');
      expect(code.names, contains('x'));
      expect(opcodes('(define x 5) x'), contains(LispOp.storeName));
      expect(opcodes('(define x 5) x'), contains(LispOp.loadName));
    });

    test('test_empty_program', () {
      final code = compile('');
      expect(code.instructions.length, 1);
      expect(code.instructions[0].opcode, LispOp.halt);
    });

    test('test_empty_list', () {
      expect(opcodes('()'), contains(LispOp.loadNil));
    });
  });

  group('print', () {
    test('test_print_compiles', () {
      final ops = opcodes('(print 42)');
      expect(ops, contains(LispOp.print));
      expect(ops, contains(LispOp.loadConst));
    });
  });

  group('value semantics', () {
    test('values_compare_hash_and_display', () {
      // Non-const instances throughout: identical const canonical
      // instances would short-circuit == without running it.
      expect(ValueInteger(1) == ValueInteger(1), isTrue);
      expect(ValueInteger(1) == ValueInteger(2), isFalse);
      expect(ValueInteger(1).hashCode, ValueInteger(1).hashCode);
      expect(ValueInteger(1).toString(), '1');
      expect(ValueString('a') == ValueString('a'), isTrue);
      expect(ValueString('a') == ValueString('b'), isFalse);
      expect(ValueString('a').hashCode, ValueString('a').hashCode);
      expect(ValueString('a').toString(), 'a');
      expect(ValueBool(true) == ValueBool(true), isTrue);
      expect(ValueBool(true) == ValueBool(false), isFalse);
      expect(ValueBool(true).hashCode, ValueBool(true).hashCode);
      expect(ValueBool(true).toString(), 't');
      expect(ValueBool(false).toString(), 'nil');
      expect(ValueNil() == ValueNil(), isTrue);
      expect(ValueNil().hashCode, ValueNil().hashCode);
      expect(ValueNil().toString(), 'nil');
      expect(ValueSymbol('a') == ValueSymbol('a'), isTrue);
      expect(ValueSymbol('a') == ValueSymbol('b'), isFalse);
      expect(ValueSymbol('a').hashCode, ValueSymbol('a').hashCode);
      expect(ValueSymbol('s').toString(), 's');
      expect(ValueConsAddr(3) == ValueConsAddr(3), isTrue);
      expect(ValueConsAddr(1) == ValueConsAddr(2), isFalse);
      expect(ValueConsAddr(3).hashCode, ValueConsAddr(3).hashCode);
      expect(ValueConsAddr(3).toString(), '<cons @3>');
      expect(ValueClosureAddr(4) == ValueClosureAddr(4), isTrue);
      expect(ValueClosureAddr(1) == ValueClosureAddr(2), isFalse);
      expect(ValueClosureAddr(4).hashCode, ValueClosureAddr(4).hashCode);
      expect(ValueClosureAddr(4).toString(), '<closure @4>');
      expect(ValueCode(CodeObject()) == ValueCode(CodeObject()), isTrue);
      expect(
          ValueCode(CodeObject()) ==
              ValueCode(CodeObject(instructions: [Instruction(LispOp.pop)])),
          isFalse);
      expect(
          ValueCode(CodeObject()).hashCode, ValueCode(CodeObject()).hashCode);
      expect(ValueCode(CodeObject()).toString(), '<code>');
      expect(ValueInteger(1) == 'x', isFalse);
      expect(Instruction(LispOp.add) == Instruction(LispOp.add, 1), isFalse);
      expect(Instruction(LispOp.add) == Instruction(LispOp.add), isTrue);
      expect(
          Instruction(LispOp.add).hashCode, Instruction(LispOp.add).hashCode);
      expect(Instruction(LispOp.add).toString(), contains('Instruction'));
      expect(
          CodeObject(
                  instructions: [Instruction(LispOp.pop)],
                  constants: [ValueInteger(1)],
                  names: ['x']) ==
              CodeObject(
                  instructions: [Instruction(LispOp.pop)],
                  constants: [ValueInteger(1)],
                  names: ['x']),
          isTrue);
      expect(
          CodeObject(constants: [ValueInteger(1)]) ==
              CodeObject(constants: [ValueInteger(2)]),
          isFalse);
      expect(CodeObject(names: ['x']) == CodeObject(names: ['y']), isFalse);
      expect(CodeObject() == 'x', isFalse);
      expect(CodeObject().hashCode, CodeObject().hashCode);
      expect(CompileError('a') == CompileError('a'), isTrue);
      expect(CompileError('a') == CompileError('b'), isFalse);
      expect(CompileError('a') == 'x', isFalse);
      expect(CompileError('a').hashCode, CompileError('a').hashCode);
      expect(CompileError('a').toString(), 'CompileError: a');
    });

    test('is_falsy_matches_reference_table', () {
      expect(const ValueNil().isFalsy, isTrue);
      expect(const ValueBool(false).isFalsy, isTrue);
      expect(const ValueInteger(0).isFalsy, isTrue);
      expect(const ValueBool(true).isFalsy, isFalse);
      expect(const ValueInteger(1).isFalsy, isFalse);
      expect(const ValueString('').isFalsy, isFalse);
      expect(const ValueSymbol('s').isFalsy, isFalse);
      expect(const ValueConsAddr(0).isFalsy, isFalse);
      expect(const ValueClosureAddr(0).isFalsy, isFalse);
      expect(ValueCode(CodeObject()).isFalsy, isFalse);
    });
  });

  group('error edges', () {
    test('arity_errors', () {
      expect(() => compile('(define x)'), throwsA(isA<CompileError>()));
      expect(() => compile('(define 1 2)'), throwsA(isA<CompileError>()));
      expect(() => compile('(lambda (x))'), throwsA(isA<CompileError>()));
      expect(() => compile('(lambda x x)'), throwsA(isA<CompileError>()));
      expect(() => compile('(lambda (1) x)'), throwsA(isA<CompileError>()));
      expect(() => compile('(quote 1 2)'), throwsA(isA<CompileError>()));
      expect(() => compile('(cons 1)'), throwsA(isA<CompileError>()));
      expect(() => compile('(car 1 2)'), throwsA(isA<CompileError>()));
      expect(() => compile('(+ 1)'), throwsA(isA<CompileError>()));
      expect(() => compile('(cond (1))'), throwsA(isA<CompileError>()));
      expect(() => compile('(cond 1)'), throwsA(isA<CompileError>()));
    });

    test('number_and_quote_edges', () {
      expect(() => compile('(quote "hi")'), returnsNormally);
      expect(() => compile("''x"), returnsNormally);
      expect(() => compile("'(1 . 2)"), returnsNormally);
      expect(() => compile('(1 . 2)'), returnsNormally);
      expect(() => compile('(define x 9999999999999999999999)'),
          throwsA(isA<CompileError>()));
      expect(() => compile('(define x (quote 9999999999999999999999))'),
          throwsA(isA<CompileError>()));
    });

    test('parse_errors_become_compile_errors', () {
      try {
        compile('(define x');
        fail('expected CompileError');
      } on CompileError catch (e) {
        expect(e.message, contains('Parse error:'));
      }
    });

    test('lambda_multi_body_pops_between_exprs', () {
      final code = compile('(lambda (x) x x)');
      final body = code.constants.whereType<ValueCode>().single.code;
      final ops = [for (final i in body.instructions) i.opcode];
      expect(ops.where((op) => op == LispOp.pop).length, 1);
    });

    test('cond_without_else_pushes_nil_default', () {
      final ops = opcodes('(cond ((eq 1 1) 42))');
      expect(ops, contains(LispOp.loadNil));
      expect(ops, contains(LispOp.jumpIfFalse));
    });

    test('compile_ast_accepts_preparsed_trees_and_strict_numbers', () {
      final code = compileAst([
        SList([
          SAtom(AtomKind.symbol, '+'),
          SAtom(AtomKind.number, '1'),
          SAtom(AtomKind.number, '2'),
        ])
      ]);
      expect(
          [for (final i in code.instructions) i.opcode], contains(LispOp.add));
      expect(() => compileAst([SAtom(AtomKind.number, '12a')]),
          throwsA(isA<CompileError>()));
      expect(
          () => compileAst([SAtom(AtomKind.number, '9999999999999999999999')]),
          throwsA(isA<CompileError>()));
      expect(() => compileAst([SAtom(AtomKind.number, '+5')]),
          throwsA(isA<CompileError>()));
    });
  });
}
