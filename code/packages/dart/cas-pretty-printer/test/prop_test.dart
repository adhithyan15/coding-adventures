/// Property tests for `coding_adventures_cas_pretty_printer`,
/// using the in-lane `pbt` package: rendering determinism,
/// linearity, paren balance, and 2D rectangularity — all with
/// fixed seeds.
library;

import 'package:coding_adventures_cas_pretty_printer/cas_pretty_printer.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

const _dialects = [
  MacsymaDialect(),
  MapleDialect(),
  MathematicaDialect(),
  LispDialect(),
];

/// Build a random IR tree from flat random data (bounded depth).
sir.IRNode _tree(List<BigInt> shape, List<BigInt> leaves, int cursor) {
  sir.IRNode leaf(int k) {
    final v = leaves[k % leaves.length];
    switch ((v % BigInt.from(4)).toInt()) {
      case 0:
        return sir.intNode(v.toInt() % 200 - 100);
      case 1:
        return sir.sym(['x', 'y', 'Foo'][(v % BigInt.from(3)).toInt()]);
      case 2:
        return sir.RationalNode((v % BigInt.from(7)).toInt() - 3, 4);
      default:
        return sir.flt(((v % BigInt.from(9)).toInt() - 4).toDouble() + 0.5);
    }
  }

  sir.IRNode gen(int depth, int k) {
    final pick = (shape[(cursor + k) % shape.length] % BigInt.from(9)).toInt();
    if (depth > 2 || pick < 3) {
      return leaf(k);
    }
    const heads = [
      'Add',
      'Sub',
      'Mul',
      'Div',
      'Pow',
      'Neg',
      'Sin',
      'List',
      'Equal'
    ];
    final head = heads[pick];
    final arity = head == 'Neg' ? 1 : 1 + (pick + k) % 2 + 1;
    return sir.apply(sir.sym(head),
        [for (var i = 0; i < arity; i++) gen(depth + 1, k * 4 + i + 1)]);
  }

  return gen(0, 0);
}

bool _balanced(String s, String open, String close) {
  var depth = 0;
  for (final c in s.runes) {
    final ch = String.fromCharCode(c);
    if (ch == open) {
      depth++;
    } else if (ch == close) {
      depth--;
      if (depth < 0) {
        return false;
      }
    }
  }
  return depth == 0;
}

void main() {
  group('properties', () {
    test('rendering is deterministic', () {
      final gen = Gen.tuple2(
        Gen.list(4, 12, Gen.integer(BigInt.zero, BigInt.from(100))),
        Gen.list(2, 6, Gen.integer(BigInt.from(-50), BigInt.from(50))),
      );
      _check(
        'determinism',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(6101),
          PbtOptions(numTests: 300, seed: BigInt.from(6101)),
          (rng) => gen.sample(rng),
          (t) {
            final tree = _tree(t.$1, t.$2, 0);
            for (final d in _dialects) {
              if (pretty(tree, d) != pretty(tree, d)) {
                return false;
              }
              if (pretty2d(tree, d) != pretty2d(tree, d)) {
                return false;
              }
            }
            return formatLisp(tree) == formatLisp(tree);
          },
        ),
      );
    });

    test('linear output has no newlines and balanced brackets', () {
      final gen = Gen.tuple2(
        Gen.list(4, 12, Gen.integer(BigInt.zero, BigInt.from(100))),
        Gen.list(2, 6, Gen.integer(BigInt.from(-50), BigInt.from(50))),
      );
      _check(
        'linearity',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(6102),
          PbtOptions(numTests: 300, seed: BigInt.from(6102)),
          (rng) => gen.sample(rng),
          (t) {
            final tree = _tree(t.$1, t.$2, 0);
            const open = ['(', '[', '{'];
            const close = [')', ']', '}'];
            for (final d in _dialects) {
              final out = pretty(tree, d);
              if (out.contains('\n')) {
                return false;
              }
              for (var i = 0; i < 3; i++) {
                if (!_balanced(out, open[i], close[i])) {
                  return false;
                }
              }
            }
            return true;
          },
        ),
      );
    });

    test('2d boxes are rectangular', () {
      final gen = Gen.tuple2(
        Gen.list(4, 12, Gen.integer(BigInt.zero, BigInt.from(100))),
        Gen.list(2, 6, Gen.integer(BigInt.from(-50), BigInt.from(50))),
      );
      _check(
        'rectangularity',
        checkProperty<(List<BigInt>, List<BigInt>)>(
          BigInt.from(6103),
          PbtOptions(numTests: 300, seed: BigInt.from(6103)),
          (rng) => gen.sample(rng),
          (t) {
            final tree = _tree(t.$1, t.$2, 0);
            for (final d in _dialects) {
              final rows = pretty2d(tree, d).split('\n');
              if (rows.isEmpty) {
                return false;
              }
              final width = rows.first.runes.length;
              for (final row in rows) {
                if (row.runes.length != width) {
                  return false;
                }
              }
            }
            return true;
          },
        ),
      );
    });

    test('leaves render bare', () {
      final gen = Gen.integer(BigInt.from(-200), BigInt.from(200));
      _check(
        'bare leaves',
        checkProperty<BigInt>(
          BigInt.from(6104),
          PbtOptions(numTests: 200, seed: BigInt.from(6104)),
          (rng) => gen.sample(rng),
          (n) {
            final v = n.toInt();
            for (final d in _dialects) {
              // No parens, no newlines — except the float spelling,
              // which is a dialect method result, not wrapping.
              for (final leaf in [
                sir.intNode(v),
                sir.sym('x'),
                sir.RationalNode(v, 7),
              ]) {
                final out = pretty(leaf, d);
                if (out.contains('\n') ||
                    out.contains('(') ||
                    out.contains(')')) {
                  return false;
                }
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
