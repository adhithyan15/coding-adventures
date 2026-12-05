/// Coverage-closing extras: scope quirks, silent patching, equality,
/// and handler-table semantics.
library;

import 'package:coding_adventures_bytecode_compiler/bytecode_compiler.dart';
import 'package:coding_adventures_virtual_machine/virtual_machine.dart';
import 'package:test/test.dart';

void main() {
  group('scope quirks', () {
    test('exit without active scope throws', () {
      expect(
          () => GenericCompiler().exitScope(),
          throwsA(isA<StateError>().having((e) => e.message, 'message',
              equals('Cannot exit scope: no active scope'))));
    });

    test('entering a scope while scoped drops the outer scope', () {
      final compiler = GenericCompiler();
      compiler.emit(Opcodes.loadConst, const IndexOperand(0));
      compiler.enterScope(['a']);
      compiler.emit(Opcodes.add);
      // Second enter: the outer scope is dropped (reference behavior —
      // only one active scope is kept).
      compiler.enterScope(['b']);
      final inner = compiler.exitScope();
      expect(inner.params, equals(['b']));
      // No active scope remains: the outer one is gone, not restored.
      expect(() => compiler.exitScope(), throwsStateError);
    });

    test('enter returns the active scope', () {
      final compiler = GenericCompiler();
      final scope = compiler.enterScope(['a', 'b']);
      expect(identical(scope, compiler.scope), isTrue);
      expect(scope.locals, equals({'a': 0, 'b': 1}));
      compiler.exitScope();
    });

    test('duplicate params overwrite the local slot', () {
      final compiler = GenericCompiler();
      final scope = compiler.enterScope(['x', 'x']);
      expect(scope.params, equals(['x', 'x']));
      expect(scope.locals, equals({'x': 1}));
      compiler.exitScope();
    });

    test('compile inside a scope builds top-level code', () {
      final compiler = GenericCompiler();
      compiler.registerRule('noop', (compiler, node) {});
      compiler.enterScope();
      final code = compiler.compile(
          ASTNode(ruleName: 'noop', children: []), Opcodes.halt);
      // Emissions (incl. HALT) went into the scope; the CodeObject is
      // built from the top-level lists, which are empty.
      expect(code.instructions, isEmpty);
      expect(compiler.scope!.instructions.length, equals(1));
      compiler.exitScope();
    });

    test('scope pools stay isolated from top level', () {
      final compiler = GenericCompiler();
      compiler.enterScope();
      compiler.addConstant(const IntValue(1));
      compiler.addName('inner');
      compiler.emit(Opcodes.loadConst, const IndexOperand(0));
      final scope = compiler.exitScope();
      expect(scope.constants.length, equals(1));
      expect(scope.names, equals(['inner']));
      expect(compiler.constants, isEmpty);
      expect(compiler.names, isEmpty);
      expect(compiler.instructions, isEmpty);
    });
  });

  group('emission edges', () {
    test('patch out of range is silent', () {
      final compiler = GenericCompiler();
      compiler.emit(Opcodes.halt);
      compiler.patchJump(-1, 5);
      compiler.patchJump(7, 5);
      expect(compiler.instructions.length, equals(1));
      expect(compiler.instructions[0].operand, isNull);
    });

    test('jump placeholder is index zero', () {
      final compiler = GenericCompiler();
      final idx = compiler.emitJump(Opcodes.jump);
      expect(compiler.instructions[idx].operand, equals(const IndexOperand(0)));
    });

    test('constants are not deduplicated', () {
      final compiler = GenericCompiler();
      final a = compiler.addConstant(const IntValue(9));
      final b = compiler.addConstant(const IntValue(9));
      expect(a, equals(0));
      expect(b, equals(1));
      expect(compiler.constants.length, equals(2));
    });

    test('names dedup inside scopes too', () {
      final compiler = GenericCompiler();
      compiler.enterScope();
      expect(compiler.addName('n'), equals(0));
      expect(compiler.addName('n'), equals(0));
      expect(compiler.scope!.names.length, equals(1));
      compiler.exitScope();
    });

    test('later rule registration wins', () {
      final compiler = GenericCompiler();
      compiler.registerRule('r', (compiler, node) {
        compiler.emit(Opcodes.halt);
      });
      compiler.registerRule('r', (compiler, node) {
        compiler.emit(Opcodes.add);
      });
      final code = compiler.compile(ASTNode(ruleName: 'r', children: []));
      expect(code.instructions.length, equals(1));
      expect(code.instructions[0].opcode, equals(Opcodes.add));
    });

    test('compileNode on a token is a no-op', () {
      final compiler = GenericCompiler();
      compiler.compileNode(
          const TokenChild(TokenNode(tokenType: 'INTEGER', value: '1')));
      expect(compiler.instructions, isEmpty);
    });
  });

  group('equality', () {
    test('ast nodes compare by rule and children', () {
      ASTNode make() => ASTNode(ruleName: 'n', children: [
            const TokenChild(TokenNode(tokenType: 'T', value: 'v')),
          ]);
      expect(make() == make(), isTrue);
      expect(make().hashCode, equals(make().hashCode));
      expect(
          make() ==
              ASTNode(ruleName: 'm', children: [
                const TokenChild(TokenNode(tokenType: 'T', value: 'v')),
              ]),
          isFalse);
      expect(
          make() ==
              ASTNode(ruleName: 'n', children: [
                const TokenChild(TokenNode(tokenType: 'T', value: 'w')),
              ]),
          isFalse);
      expect(make() == ASTNode(ruleName: 'n', children: []), isFalse);
      expect(make() == 'n', isFalse);
    });

    test('children compare by variant and payload', () {
      const t = TokenChild(TokenNode(tokenType: 'T', value: 'v'));
      expect(t == t, isTrue);
      expect(t.hashCode, equals(t.hashCode));
      expect(t == const TokenChild(TokenNode(tokenType: 'T', value: 'w')),
          isFalse);
      expect(t == const TokenChild(TokenNode(tokenType: 'U', value: 'v')),
          isFalse);
      final n = NodeChild(ASTNode(ruleName: 'n', children: []));
      expect(n == n, isTrue);
      expect(n.hashCode, equals(n.hashCode));
      expect(n == NodeChild(ASTNode(ruleName: 'm', children: [])), isFalse);
      expect(t == n, isFalse);
      expect(n == t, isFalse);
    });

    test('scopes compare field by field', () {
      CompilerScope make() {
        final compiler = GenericCompiler();
        compiler.enterScope(['p']);
        compiler.addConstant(const IntValue(1));
        compiler.addName('n');
        compiler.emit(Opcodes.halt);
        return compiler.exitScope();
      }

      expect(make() == make(), isTrue);
      expect(make().hashCode, equals(make().hashCode));

      CompilerScope mutate(void Function(GenericCompiler compiler) extra) {
        final compiler = GenericCompiler();
        compiler.enterScope(['p']);
        compiler.addConstant(const IntValue(1));
        compiler.addName('n');
        compiler.emit(Opcodes.halt);
        extra(compiler);
        return compiler.exitScope();
      }

      expect(
          make() == mutate((compiler) => compiler.emit(Opcodes.add)), isFalse);
      expect(
          make() ==
              mutate((compiler) => compiler.addConstant(const IntValue(2))),
          isFalse);
      expect(make() == mutate((compiler) => compiler.addName('o')), isFalse);
      final otherCompiler = GenericCompiler();
      otherCompiler.enterScope(['q']);
      final otherParams = otherCompiler.exitScope();
      expect(make() == otherParams, isFalse);

      // Same shape, different locals (locals is a public field).
      final sameA = make();
      final sameB = make();
      sameB.locals['rogue'] = 9;
      expect(sameA == sameB, isFalse);
      final sameC = make();
      sameC.locals['p'] = 99;
      expect(sameA == sameC, isFalse);

      expect(make() == 'scope', isFalse);
    });
  });
}
