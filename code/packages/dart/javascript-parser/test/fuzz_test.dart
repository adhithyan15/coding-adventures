/// Hostile-input fuzz campaign for
/// `coding_adventures_javascript_parser`, using the in-lane `fuzz`
/// package: raw bytes decode (malformed sequences become U+FFFD, like
/// any caller-supplied string) and drive [parseJavascriptProgram]
/// across a rotating sample of editions. Only [LexerError], the
/// `'JavaScript parse failed: …'` string wrapper, and [BridgeError]
/// may escape; every successful run must re-parse deterministically
/// and survive a JSON round-trip. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_javascript_ast/javascript_ast.dart' as jsast;
import 'package:coding_adventures_javascript_parser/javascript_parser.dart';
import 'package:coding_adventures_javascript_tokens/javascript_tokens.dart';
import 'package:coding_adventures_lexer/lexer.dart';
import 'package:test/test.dart';

FuzzOutcome target(Uint8List input, CoverageBitmap cov) {
  final text = utf8.decode(input, allowMalformed: true);
  final version = EsVersion.values[input.length % EsVersion.values.length];
  cov.recordEdge(input.length % 64);
  late final jsast.Program program;
  try {
    program = parseJavascriptProgram(text, version);
  } on LexerError catch (e) {
    cov.recordEdge(100 + (e.line % 8));
    if (e.errorId.isEmpty || e.line < 1 || e.column < 1) {
      return const OutcomeCrash('model-divergence', ['error-shape']);
    }
    return const OutcomePass();
  } on String catch (e) {
    cov.recordEdge(108);
    if (!e.startsWith('JavaScript parse failed')) {
      return OutcomeCrash('unexpected-exception', ['rogue-string-throw']);
    }
    return const OutcomePass();
  } on BridgeError catch (e) {
    cov.recordEdge(109 + (e.isUnsupportedSyntax ? 0 : 1));
    if (e.message.isEmpty) {
      return const OutcomeCrash('model-divergence', ['error-shape']);
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
  }
  cov.recordEdge(200 + (program.body.length % 16));
  // Determinism: a second parse must produce identical JSON.
  final json = program.toJsonString();
  late final String again;
  try {
    again = parseJavascriptProgram(text, version).toJsonString();
  } catch (e) {
    return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
  }
  if (again != json) {
    return const OutcomeCrash('model-divergence', ['nondeterministic']);
  }
  // JSON fixed point: one deserialize trip must reach a stable form (exact
  // round-trip equality is not a reference property — see properties_test).
  try {
    final once = jsast.Program.fromJson(
      jsonDecode(json) as Map<String, Object?>,
    );
    final twice = jsast.Program.fromJson(
      jsonDecode(once.toJsonString()) as Map<String, Object?>,
    );
    if (twice != once) {
      return const OutcomeCrash('model-divergence', ['round-trip']);
    }
  } catch (e) {
    return OutcomeCrash('unexpected-exception', [e.runtimeType.toString()]);
  }
  return const OutcomePass();
}

void main() {
  test('fuzz hostile bytes fail closed and stay consistent', () {
    final seeds = [
      Uint8List(0),
      Uint8List.fromList([0]),
      Uint8List.fromList(
          utf8.encode('var foo = [23]\n-->[0];\nfoo(42, /re/g, `t\${x}`);\n')),
      Uint8List.fromList(
          utf8.encode('#!/usr/bin/env node\nlet s = "a"; /* c */ 10n / 2n;\n')),
      Uint8List.fromList(
          utf8.encode('a / b / c; x = `\${a.x} \${b ? c : d}`;\n')),
      Uint8List.fromList(
          utf8.encode('class C extends B { #m(){} static { f(); } }\n')),
      Uint8List.fromList(
          utf8.encode('import x, {a as b} from "m"; export default x ?? y;\n')),
      Uint8List.fromList(
          utf8.encode('async function* g(){ yield await x; } g?.();\n')),
      Uint8List.fromList(
          utf8.encode('for (let [a] of b) try { throw a?.b; } catch { }\n')),
      Uint8List.fromList(utf8.encode('/// unterminated {{{\'\'\' ``` § €\n')),
      Uint8List.fromList(List.filled(64, 0xFF)),
      Uint8List.fromList(List.generate(128, (i) => (i * 31 + 7) & 255)),
    ];
    final report = fuzzTarget(
      seeds,
      FuzzOptions(maxIterations: 2000, seed: BigInt.from(9210)),
      target,
    );
    expect(report.crashes, isEmpty,
        reason: report.crashes
            .map((c) => '${c.kind} ${c.frames.join(',')}')
            .join('\n'));
    expect(report.iterations, 2000);
  }, timeout: const Timeout(Duration(minutes: 10)));
}
