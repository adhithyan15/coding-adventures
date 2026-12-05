/// Hostile-input fuzz campaign for the starlark-ast-to-bytecode-compiler
/// lane over the in-lane `fuzz` package: raw bytes decode into hostile
/// ASTs (unknown rules, wrong-shape children, hostile token values).
/// Only engine errors ([StateError] for malformed shapes, [RangeError]
/// for empty child lists — the reference panics on both) may escape;
/// every accepted input must compile deterministically. Shapes that
/// hang the reference itself (an if/elif condition with no following
/// suite) are excluded by construction. Fixed seed.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_bytecode_compiler/bytecode_compiler.dart'
    as bc;
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_starlark_ast_to_bytecode_compiler/starlark_ast_to_bytecode_compiler.dart'
    as slbc;
import 'package:coding_adventures_starlark_compiler/starlark_compiler.dart'
    as sl;
import 'package:coding_adventures_virtual_machine/virtual_machine.dart' as vm;
import 'package:test/test.dart';

const _rules = [
  'file',
  'assign_stmt',
  'return_stmt',
  'if_stmt',
  'for_stmt',
  'expression',
  'arith',
  'term',
  'comparison',
  'comp_op',
  'atom',
  'primary',
  'suffix',
  'list_expr',
  'dict_expr',
  'unknown_rule',
];

const _tokenTypes = ['INT', 'NAME', 'STRING', 'PLUS', 'WEIRD'];

String hostileValue(int b) {
  switch (b % 8) {
    case 0:
      return '';
    case 1:
      return 'x' * (b % 16);
    case 2:
      return '"unclosed';
    case 3:
      return '99999999999999999999999';
    case 4:
      return '-3.14e999';
    case 5:
      return 'é\x00\n';
    case 6:
      return 'if';
    default:
      return 'v$b';
  }
}

bc.ASTNode treeFromBytes(Uint8List input) {
  var cursor = 0;
  int next() => cursor < input.length ? input[cursor++] : 0;

  bc.ASTChild child(int depth) {
    final b = next();
    if (depth >= 6 || b % 3 == 0) {
      return bc.TokenChild(bc.TokenNode(
          tokenType: _tokenTypes[b % _tokenTypes.length],
          value: hostileValue(b)));
    }
    final rule = _rules[b % _rules.length];
    final kids = <bc.ASTChild>[];
    final width = b % 4;
    if (rule == 'if_stmt') {
      // Complete shape only: [if, cond, colon, suite]. A condition
      // with no following suite hangs the reference scan itself.
      kids.add(bc.TokenChild(const bc.TokenNode(tokenType: 'IF', value: 'if')));
      kids.add(child(depth + 1));
      kids.add(
          bc.TokenChild(const bc.TokenNode(tokenType: 'COLON', value: ':')));
      kids.add(bc.NodeChild(bc.ASTNode(ruleName: 'suite', children: [
        bc.TokenChild(const bc.TokenNode(tokenType: 'PASS', value: 'pass')),
      ])));
    } else {
      for (var i = 0; i < width; i++) {
        kids.add(child(depth + 1));
      }
    }
    return bc.NodeChild(bc.ASTNode(ruleName: rule, children: kids));
  }

  final top = child(0);
  if (top is bc.NodeChild) return top.node;
  return bc.ASTNode(ruleName: 'atom', children: [top]);
}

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

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  cov.recordEdge(input.length % 64);
  cov.recordEdge(text.length % 64);

  String? run() {
    final compiler = slbc.createStarlarkCompiler();
    try {
      final code = compiler.compile(treeFromBytes(input), sl.Op.halt.byteValue);
      cov.recordEdge(code.instructions.length % 64);
      return fingerprint(code);
    } on StateError {
      return null; // malformed shape rejected (reference panics)
    } on RangeError {
      return null; // empty child list rejected (reference panics)
    }
  }

  try {
    final a = run();
    final b = run();
    if (a != b) {
      return const OutcomeCrash('model-divergence', ['nondeterministic']);
    }
    return const OutcomePass();
  } catch (_) {
    return const OutcomeCrash('unexpected-throw', ['compile']);
  }
}

void main() {
  test('fuzz hostile ASTs fail closed and stay deterministic', () {
    final corpus = <Uint8List>[
      Uint8List.fromList([0, 1, 2, 3]),
      Uint8List.fromList([255, 255, 255, 255]),
      Uint8List.fromList([10, 10, 10, 10, 10]),
      Uint8List(0),
    ];
    final report = fuzzTarget(
      corpus,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(888), maxInputLen: 64),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames} ${c.minimalInput}')
            .join('\n'));
    expect(report.iterations, equals(2000));
  });
}
