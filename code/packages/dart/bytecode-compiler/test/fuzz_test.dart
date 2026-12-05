/// Hostile-input fuzz campaign for the bytecode-compiler lane over the
/// in-lane `fuzz` package: raw bytes decode into hostile ASTs (unknown
/// rules, deep nesting, hostile tokens) compiled with total handlers.
/// Compilation must never throw and must be deterministic. Fixed seed.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_bytecode_compiler/bytecode_compiler.dart'
    as bc;
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_virtual_machine/virtual_machine.dart' as vm;
import 'package:test/test.dart';

void registerTotal(bc.GenericCompiler compiler) {
  void total(bc.GenericCompiler compiler, bc.ASTNode node) {
    for (final child in node.children) {
      compiler.compileNode(child);
    }
    final idx = compiler.addConstant(vm.IntValue(node.ruleName.length));
    compiler.emit(vm.Opcodes.loadConst, vm.IndexOperand(idx));
  }

  for (var r = 0; r < 4; r++) {
    compiler.registerRule('r$r', total);
  }
}

/// Builds a hostile AST: depth/width/rules/tokens all input-driven but
/// structurally bounded (depth <= 8, width <= 4).
bc.ASTNode treeFromBytes(Uint8List input, int Function() next) {
  bc.ASTChild child(int depth) {
    final b = next();
    if (depth >= 8 || b % 3 == 0) {
      return bc.TokenChild(
          bc.TokenNode(tokenType: 'T${b % 5}', value: 'v${b % 11}'));
    }
    final kids = <bc.ASTChild>[];
    final width = b % 5;
    for (var i = 0; i < width; i++) {
      kids.add(child(depth + 1));
    }
    // Rule r4+ are unregistered: exercises pass-through. Byte 255 forces
    // an empty-rules edge via rule name ''.
    final rule = b == 255 ? '' : 'r${b % 6}';
    return bc.NodeChild(bc.ASTNode(ruleName: rule, children: kids));
  }

  final top = child(0);
  if (top is bc.NodeChild) return top.node;
  return bc.ASTNode(ruleName: 'r0', children: [top]);
}

String fingerprint(vm.CodeObject code) {
  final sb = StringBuffer();
  for (final instr in code.instructions) {
    sb.write('${instr.opcode}:${instr.operand};');
  }
  sb.write('|${code.constants.length}|${code.names.length}');
  return sb.toString();
}

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  cov.recordEdge(text.length % 64);
  var cursor = 0;
  int next() => cursor < input.length ? input[cursor++] : 0;

  String? run() {
    final compiler = bc.GenericCompiler();
    registerTotal(compiler);
    final ast = treeFromBytes(input, next);
    cursor = 0;
    final code = compiler.compile(ast, vm.Opcodes.halt);
    cov.recordEdge(code.instructions.length % 64);
    return fingerprint(code);
  }

  try {
    final a = run();
    cursor = 0;
    final b = run();
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    return const OutcomePass();
  } catch (_) {
    // Compilation over total handlers must never throw; any escape
    // (including Errors) is a fail-closed violation. Re-catch as crash.
    return const OutcomeCrash('unexpected-throw', ['compile']);
  }
}

void main() {
  test('fuzz hostile ASTs never throw and stay deterministic', () {
    final corpus = <Uint8List>[
      Uint8List.fromList([0, 1, 2, 3]),
      Uint8List.fromList([255, 255, 255, 255]),
      Uint8List.fromList([4, 4, 4, 4, 4, 4]),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(666), maxInputLen: 64),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(2000));
  });
}
