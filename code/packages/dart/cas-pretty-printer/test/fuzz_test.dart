/// Fuzz campaign for `coding_adventures_cas_pretty_printer`,
/// using the in-lane `fuzz` package: hostile bytes build IR tree
/// soup, and the model asserts totality (rendering never throws),
/// determinism, paren balance, and 2D rectangularity. Fixed seed,
/// so the campaign reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_cas_pretty_printer/cas_pretty_printer.dart';
import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

const _dialects = [
  MacsymaDialect(),
  MapleDialect(),
  MathematicaDialect(),
  LispDialect(),
];

const _heads = [
  'Add',
  'Sub',
  'Mul',
  'Div',
  'Pow',
  'Neg',
  'Sin',
  'List',
  'Equal',
  'And',
  'Foo',
  'D',
];

const _names = ['x', 'y', 'a1', 'Foo', 'ImaginaryUnit', ''];

sir.IRNode _leaf(int b1, int b2) {
  switch (b1 % 6) {
    case 0:
      return sir.intNode((b2 - 128) * 1009);
    case 1:
      return sir.sym(_names[b2 % _names.length]);
    case 2:
      return sir.RationalNode((b2 % 9) - 4, (b2 % 7) + 1);
    case 3:
      return sir.flt(((b2 % 9) - 4).toDouble() + 0.5);
    case 4:
      return sir.strNode('s$b2');
    default:
      return sir.sym('x');
  }
}

sir.IRNode _tree(Uint8List input, int Function() b, int depth) {
  if (depth > 3 || b() % 3 == 0) {
    return _leaf(b(), b());
  }
  final head = sir.sym(_heads[b() % _heads.length]);
  final n = b() % 4;
  // Non-symbol heads sometimes (higher-order shape).
  final h = b() % 8 == 0 ? _tree(input, b, depth + 1) : head;
  return sir.apply(h, [for (var i = 0; i < n; i++) _tree(input, b, depth + 1)]);
}

bool _balanced(String s) {
  var paren = 0;
  var square = 0;
  var curly = 0;
  for (final c in s.runes) {
    final ch = String.fromCharCode(c);
    switch (ch) {
      case '(':
        paren++;
      case ')':
        paren--;
      case '[':
        square++;
      case ']':
        square--;
      case '{':
        curly++;
      case '}':
        curly--;
    }
    if (paren < 0 || square < 0 || curly < 0) {
      return false;
    }
  }
  return paren == 0 && square == 0 && curly == 0;
}

bool _rectangular(String s) {
  final rows = s.split('\n');
  if (rows.isEmpty) {
    return false;
  }
  final width = rows.first.runes.length;
  return rows.every((r) => r.runes.length == width);
}

String _renderAll(sir.IRNode tree) {
  final buf = StringBuffer();
  for (final d in _dialects) {
    buf.write(pretty(tree, d));
    buf.write('\n');
    buf.write(pretty2d(tree, d));
    buf.write('\n');
  }
  buf.write(formatLisp(tree));
  return buf.toString();
}

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var j = 0;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  try {
    final tree = _tree(input, b, 0);
    cov.recordEdge(40 + j % 32);
    final r1 = _renderAll(tree);
    cov.recordEdge(60 + r1.length % 64);
    final r2 = _renderAll(tree);
    if (r1 != r2) {
      return OutcomeCrash('nondeterministic', ['render']);
    }
    for (final d in _dialects) {
      if (!_balanced(pretty(tree, d))) {
        return OutcomeCrash('unbalanced', ['linear', d.name()]);
      }
      if (!_rectangular(pretty2d(tree, d))) {
        return OutcomeCrash('ragged', ['2d', d.name()]);
      }
      if (pretty(tree, d).contains('\n')) {
        return OutcomeCrash('multiline', ['linear', d.name()]);
      }
    }
    return const OutcomePass();
  } catch (e) {
    return OutcomeCrash(e.runtimeType.toString(), ['fuzz-target']);
  }
}

List<Uint8List> get _corpus => [
      Uint8List(0),
      Uint8List.fromList(List<int>.filled(16, 0x00)),
      Uint8List.fromList(List<int>.filled(32, 0xff)),
      Uint8List.fromList(List<int>.generate(48, (i) => (i * 7 + 3) & 0xff)),
    ];

/// Runs the campaign over [_corpus] with [_target].
///
/// The committed test uses the defaults (2,000 iterations, seed
/// 661); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(661)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, well-formed', () {
      final report = runCampaign();
      expect(report.crashes, isEmpty,
          reason: report.crashes
              .map((c) =>
                  '${c.signature} ${c.kind} ${c.frames} input=${c.minimalInput}')
              .join('; '));
      expect(report.iterations, greaterThan(100));
      expect(report.totalEdges, greaterThan(5));
    });
  });
}
