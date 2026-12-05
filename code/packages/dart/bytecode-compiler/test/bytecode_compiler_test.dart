/// Faithful mirrors of the reference `bytecode-compiler` test suite:
/// all 14 `#[test]`s, same handlers, same assertions.
library;

import 'package:coding_adventures_bytecode_compiler/bytecode_compiler.dart';
import 'package:coding_adventures_virtual_machine/virtual_machine.dart';
import 'package:test/test.dart';

// ── Test compile handlers (mirrors of the reference test handlers) ───

/// "number" nodes: emit LOAD_CONST with the number value.
void compileNumber(GenericCompiler compiler, ASTNode node) {
  final first = node.children.isEmpty ? null : node.children.first;
  if (first is TokenChild) {
    final val = int.tryParse(first.token.value) ?? 0;
    final idx = compiler.addConstant(IntValue(val));
    compiler.emit(Opcodes.loadConst, IndexOperand(idx));
  }
}

/// "add" nodes: compile left, compile right, emit ADD.
void compileAdd(GenericCompiler compiler, ASTNode node) {
  if (node.children.isNotEmpty) {
    compiler.compileNode(node.children.first);
  }
  if (node.children.length > 1) {
    compiler.compileNode(node.children[1]);
  }
  compiler.emit(Opcodes.add);
}

/// "assign" nodes: compile value, emit STORE_NAME.
void compileAssign(GenericCompiler compiler, ASTNode node) {
  final first = node.children.isEmpty ? null : node.children.first;
  if (first is! TokenChild) return;
  final name = first.token.value;
  if (node.children.length > 1) {
    compiler.compileNode(node.children[1]);
  }
  final nameIdx = compiler.addName(name);
  compiler.emit(Opcodes.storeName, IndexOperand(nameIdx));
}

/// "print" nodes: compile the argument, emit PRINT.
void compilePrint(GenericCompiler compiler, ASTNode node) {
  if (node.children.isNotEmpty) {
    compiler.compileNode(node.children.first);
  }
  compiler.emit(Opcodes.print);
}

/// "var" nodes: emit LOAD_NAME.
void compileVar(GenericCompiler compiler, ASTNode node) {
  final first = node.children.isEmpty ? null : node.children.first;
  if (first is TokenChild) {
    final nameIdx = compiler.addName(first.token.value);
    compiler.emit(Opcodes.loadName, IndexOperand(nameIdx));
  }
}

/// "program" nodes: compile all children.
void compileProgram(GenericCompiler compiler, ASTNode node) {
  for (final child in node.children) {
    compiler.compileNode(child);
  }
}

/// A test compiler with handlers for the mini-language.
GenericCompiler makeTestCompiler() {
  final compiler = GenericCompiler();
  compiler.registerRule('program', compileProgram);
  compiler.registerRule('number', compileNumber);
  compiler.registerRule('add', compileAdd);
  compiler.registerRule('assign', compileAssign);
  compiler.registerRule('print', compilePrint);
  compiler.registerRule('var', compileVar);
  return compiler;
}

/// A token AST child.
ASTChild token(String tokenType, String value) =>
    TokenChild(TokenNode(tokenType: tokenType, value: value));

/// A node AST child.
ASTChild node(String ruleName, List<ASTChild> children) =>
    NodeChild(ASTNode(ruleName: ruleName, children: children));

void main() {
  group('basic compilation', () {
    test('compile number', () {
      final compiler = makeTestCompiler();
      final ast = ASTNode(
        ruleName: 'number',
        children: [token('INTEGER', '42')],
      );
      final code = compiler.compile(ast, Opcodes.halt);
      expect(code.instructions.length, equals(2)); // LOAD_CONST + HALT
      expect(code.constants.length, equals(1));
      final first = code.constants[0];
      if (first is! IntValue || first.value != 42) {
        fail('Expected Int(42), got $first');
      }
    });

    test('compile addition', () {
      // AST: add(number(10), number(20))
      final compiler = makeTestCompiler();
      final ast = ASTNode(
        ruleName: 'add',
        children: [
          node('number', [token('INTEGER', '10')]),
          node('number', [token('INTEGER', '20')]),
        ],
      );
      final code = compiler.compile(ast, Opcodes.halt);
      // LOAD_CONST 0, LOAD_CONST 1, ADD, HALT
      expect(code.instructions.length, equals(4));
      expect(code.constants.length, equals(2));
    });

    test('compile assignment', () {
      // AST: assign("x", number(42))
      final compiler = makeTestCompiler();
      final ast = ASTNode(
        ruleName: 'assign',
        children: [
          token('IDENTIFIER', 'x'),
          node('number', [token('INTEGER', '42')]),
        ],
      );
      final code = compiler.compile(ast);
      // LOAD_CONST 0, STORE_NAME 0
      expect(code.instructions.length, equals(2));
      expect(code.names, equals(['x']));
    });

    test('compile program', () {
      // program { assign("x", number(42)), print(var("x")) }
      final compiler = makeTestCompiler();
      final ast = ASTNode(
        ruleName: 'program',
        children: [
          node(
            'assign',
            [
              token('IDENTIFIER', 'x'),
              node('number', [token('INTEGER', '42')]),
            ],
          ),
          node(
            'print',
            [
              node('var', [token('IDENTIFIER', 'x')])
            ],
          ),
        ],
      );
      final code = compiler.compile(ast, Opcodes.halt);
      // LOAD_CONST, STORE_NAME, LOAD_NAME, PRINT, HALT
      expect(code.instructions.length, equals(5));
    });
  });

  group('jump patching', () {
    test('emit and patch jump', () {
      final compiler = GenericCompiler();

      // Emit some instructions, then a jump
      compiler.emit(Opcodes.loadConst, const IndexOperand(0));
      final jumpIdx = compiler.emitJump(Opcodes.jumpIfFalse);
      compiler.emit(Opcodes.loadConst, const IndexOperand(1));
      compiler.emit(Opcodes.print);

      // Patch the jump to point to the current offset (after PRINT)
      compiler.patchJump(jumpIdx);

      // The jump instruction should now point to index 4
      final operand = compiler.instructions[jumpIdx].operand;
      if (operand is! IndexOperand || operand.index != 4) {
        fail('Expected Index(4), got $operand');
      }
    });

    test('emit jump with explicit target', () {
      final compiler = GenericCompiler();
      final jumpIdx = compiler.emitJump(Opcodes.jump);
      compiler.patchJump(jumpIdx, 10);

      final operand = compiler.instructions[jumpIdx].operand;
      if (operand is! IndexOperand || operand.index != 10) {
        fail('Expected Index(10), got $operand');
      }
    });
  });

  group('constants and names', () {
    test('add constant', () {
      final compiler = GenericCompiler();
      final idx0 = compiler.addConstant(const IntValue(42));
      final idx1 = compiler.addConstant(const StrValue('hello'));
      expect(idx0, equals(0));
      expect(idx1, equals(1));
      expect(compiler.constants.length, equals(2));
    });

    test('add name dedup', () {
      final compiler = GenericCompiler();
      final idx0 = compiler.addName('x');
      final idx1 = compiler.addName('y');
      final idx2 = compiler.addName('x'); // existing index
      expect(idx0, equals(0));
      expect(idx1, equals(1));
      expect(idx2, equals(0)); // deduplicated
      expect(compiler.names.length, equals(2));
    });
  });

  group('scopes', () {
    test('enter exit scope', () {
      final compiler = GenericCompiler();

      // Emit at top level
      compiler.emit(Opcodes.loadConst, const IndexOperand(0));
      expect(compiler.instructions.length, equals(1));

      // Enter scope
      compiler.enterScope(['a', 'b']);
      expect(compiler.instructions.length, equals(0)); // fresh scope

      // Emit inside scope
      compiler.emit(Opcodes.loadLocal, const IndexOperand(0));
      compiler.emit(Opcodes.loadLocal, const IndexOperand(1));
      compiler.emit(Opcodes.add);

      // Exit scope
      final scope = compiler.exitScope();
      expect(scope.instructions.length, equals(3));
      expect(scope.params, equals(['a', 'b']));

      // Parent state restored
      expect(compiler.instructions.length, equals(1));
    });

    test('compile nested', () {
      final compiler = makeTestCompiler();

      // Emit something at top level first
      compiler.addConstant(const IntValue(0));

      // Compile a nested AST
      final nestedAst = ASTNode(
        ruleName: 'add',
        children: [
          node('number', [token('INTEGER', '5')]),
          node('number', [token('INTEGER', '3')]),
        ],
      );
      final nestedCode = compiler.compileNested(nestedAst);
      expect(nestedCode.instructions.length,
          equals(3)); // LOAD_CONST, LOAD_CONST, ADD
      expect(nestedCode.constants.length, equals(2));

      // Top-level state should be intact
      expect(compiler.constants.length, equals(1));
    });
  });

  group('tokens and defaults', () {
    test('compile token is noop', () {
      final compiler = GenericCompiler();
      const tokenNode = TokenNode(tokenType: 'INTEGER', value: '42');
      compiler.compileToken(tokenNode);
      // Should not emit any instructions
      expect(compiler.instructions.length, equals(0));
    });

    test('unregistered rule compiles children', () {
      final compiler = makeTestCompiler();
      // "wrapper" has no handler, so it should pass through to children
      final ast = ASTNode(
        ruleName: 'wrapper',
        children: [
          node('number', [token('INTEGER', '7')])
        ],
      );
      final code = compiler.compile(ast);
      // Should have compiled the number child
      expect(code.instructions.length, equals(1));
      expect(code.constants.length, equals(1));
    });

    test('current offset', () {
      final compiler = GenericCompiler();
      expect(compiler.currentOffset(), equals(0));
      compiler.emit(Opcodes.loadConst, const IndexOperand(0));
      expect(compiler.currentOffset(), equals(1));
      compiler.emit(Opcodes.add);
      expect(compiler.currentOffset(), equals(2));
    });
  });

  group('integration', () {
    test('compile and execute', () {
      // Full pipeline: AST -> bytecode -> execution.
      // Program: x = 10 + 20; print(x)
      final compiler = makeTestCompiler();
      final ast = ASTNode(
        ruleName: 'program',
        children: [
          node(
            'assign',
            [
              token('IDENTIFIER', 'x'),
              node(
                'add',
                [
                  node('number', [token('INTEGER', '10')]),
                  node('number', [token('INTEGER', '20')]),
                ],
              ),
            ],
          ),
          node(
            'print',
            [
              node('var', [token('IDENTIFIER', 'x')])
            ],
          ),
        ],
      );
      final code = compiler.compile(ast, Opcodes.halt);

      // Now execute the compiled bytecode.
      String? vmLoadConst(GenericVM vm, Instruction instr, CodeObject code) {
        final operand = instr.operand;
        if (operand is! IndexOperand) {
          throw const InvalidOperandError('need index');
        }
        vm.push(code.constants[operand.index]);
        return null;
      }

      String? vmStoreName(GenericVM vm, Instruction instr, CodeObject code) {
        final operand = instr.operand;
        if (operand is! IndexOperand) {
          throw const InvalidOperandError('need index');
        }
        final val = vm.pop();
        vm.variables[code.names[operand.index]] = val;
        return null;
      }

      String? vmLoadName(GenericVM vm, Instruction instr, CodeObject code) {
        final operand = instr.operand;
        if (operand is! IndexOperand) {
          throw const InvalidOperandError('need index');
        }
        final val = vm.variables[code.names[operand.index]];
        if (val == null) {
          throw UndefinedNameError(code.names[operand.index]);
        }
        vm.push(val);
        return null;
      }

      String? vmAdd(GenericVM vm, Instruction instr, CodeObject code) {
        final b = vm.pop();
        final a = vm.pop();
        if (a is IntValue && b is IntValue) {
          vm.push(IntValue(a.value + b.value));
          return null;
        }
        throw const VMTypeError('ADD needs ints');
      }

      String? vmPrint(GenericVM vm, Instruction instr, CodeObject code) {
        final val = vm.pop();
        vm.output.add(val.toString());
        return null;
      }

      String? vmHalt(GenericVM vm, Instruction instr, CodeObject code) {
        vm.halted = true;
        return null;
      }

      final vm = GenericVM();
      vm.registerOpcode(Opcodes.loadConst, vmLoadConst);
      vm.registerOpcode(Opcodes.storeName, vmStoreName);
      vm.registerOpcode(Opcodes.loadName, vmLoadName);
      vm.registerOpcode(Opcodes.add, vmAdd);
      vm.registerOpcode(Opcodes.print, vmPrint);
      vm.registerOpcode(Opcodes.halt, vmHalt);

      vm.execute(code);
      expect(vm.output, equals(['30']));
    });
  });
}
