/// Mirrors of the reference `cas-pretty-printer` integration
/// tests (`tests/tests.rs`, themselves mirrors of the Python
/// reference tests): exact rendering assertions across all four
/// dialects, the head-formatter registry, and 2D box layout.
library;

import 'package:coding_adventures_cas_pretty_printer/cas_pretty_printer.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;
import 'package:test/test.dart';

String macsyma(sir.IRNode node) => pretty(node, const MacsymaDialect());

String mathematica(sir.IRNode node) => pretty(node, const MathematicaDialect());

String maple(sir.IRNode node) => pretty(node, const MapleDialect());

void main() {
  group('printer', () {
    // ---- MACSYMA dialect — leaf nodes ----

    test('macsyma integer positive', () {
      expect(macsyma(sir.intNode(42)), equals('42'));
    });

    test('macsyma integer negative at top', () {
      // At the top level (min_prec = 0), negative literals are not wrapped.
      expect(macsyma(sir.intNode(-5)), equals('-5'));
    });

    test('macsyma rational', () {
      expect(macsyma(sir.RationalNode(3, 4)), equals('3/4'));
    });

    test('macsyma float', () {
      final text = macsyma(sir.flt(3.14));
      expect(text.startsWith('3.14'), isTrue, reason: "got '$text'");
    });

    test('macsyma string', () {
      expect(macsyma(sir.strNode('hello')), equals('"hello"'));
    });

    test('macsyma symbol', () {
      expect(macsyma(sir.sym('x')), equals('x'));
    });

    test('macsyma imaginary unit symbol alias', () {
      expect(macsyma(sir.sym('ImaginaryUnit')), equals('%i'));
    });

    // ---- MACSYMA dialect — binary / n-ary operators ----

    test('macsyma add two args', () {
      final x = sir.sym('x');
      expect(macsyma(sir.apply(sir.sym(sir.add), [x, sir.intNode(1)])),
          equals('x + 1'));
    });

    test('macsyma add three args', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      final c = sir.sym('c');
      expect(
          macsyma(sir.apply(sir.sym(sir.add), [a, b, c])), equals('a + b + c'));
    });

    test('macsyma mul basic', () {
      final x = sir.sym('x');
      final y = sir.sym('y');
      expect(macsyma(sir.apply(sir.sym(sir.mul), [x, y])), equals('x*y'));
    });

    test('macsyma pow basic', () {
      final x = sir.sym('x');
      expect(macsyma(sir.apply(sir.sym(sir.pow), [x, sir.intNode(2)])),
          equals('x^2'));
    });

    // ---- MACSYMA dialect — precedence and parenthesization ----

    test('macsyma add inside mul no parens', () {
      // Mul binds tighter than Add, so Mul(y,z) inside Add(x, …) needs no parens.
      final x = sir.sym('x');
      final y = sir.sym('y');
      final z = sir.sym('z');
      final expr = sir.apply(sir.sym(sir.add), [
        x,
        sir.apply(sir.sym(sir.mul), [y, z])
      ]);
      expect(macsyma(expr), equals('x + y*z'));
    });

    test('macsyma mul of add needs parens', () {
      // Add(x, y) is weaker than Mul, so it needs parens as a Mul child.
      final x = sir.sym('x');
      final y = sir.sym('y');
      final z = sir.sym('z');
      final expr = sir.apply(sir.sym(sir.mul), [
        sir.apply(sir.sym(sir.add), [x, y]),
        z
      ]);
      expect(macsyma(expr), equals('(x + y)*z'));
    });

    test('macsyma pow right associative', () {
      // a^b^c = a^(b^c) — right child of Pow needs no parens.
      final a = sir.sym('a');
      final b = sir.sym('b');
      final c = sir.sym('c');
      final expr = sir.apply(sir.sym(sir.pow), [
        a,
        sir.apply(sir.sym(sir.pow), [b, c])
      ]);
      expect(macsyma(expr), equals('a^b^c'));
    });

    test('macsyma pow left side needs parens', () {
      // Pow(Pow(a,b), c) = (a^b)^c — left child needs parens.
      final a = sir.sym('a');
      final b = sir.sym('b');
      final c = sir.sym('c');
      final expr = sir.apply(sir.sym(sir.pow), [
        sir.apply(sir.sym(sir.pow), [a, b]),
        c
      ]);
      expect(macsyma(expr), equals('(a^b)^c'));
    });

    test('macsyma negative integer in pow gets parens', () {
      // 2^(-3) — the negative integer is the Pow right child; min_prec = PREC_POW
      // and value < 0, so it gets wrapped.
      final expr =
          sir.apply(sir.sym(sir.pow), [sir.intNode(2), sir.intNode(-3)]);
      expect(macsyma(expr), equals('2^(-3)'));
    });

    test('macsyma unary neg', () {
      final x = sir.sym('x');
      expect(macsyma(sir.apply(sir.sym(sir.neg), [x])), equals('-x'));
    });

    test('macsyma neg of add needs parens', () {
      final x = sir.sym('x');
      final y = sir.sym('y');
      final expr = sir.apply(sir.sym(sir.neg), [
        sir.apply(sir.sym(sir.add), [x, y])
      ]);
      expect(macsyma(expr), equals('-(x + y)'));
    });

    // ---- MACSYMA dialect — surface sugar ----

    test('macsyma sub sugar', () {
      // Add(x, Neg(y)) sugars to Sub(x, y) → "x - y"
      final x = sir.sym('x');
      final y = sir.sym('y');
      final expr = sir.apply(sir.sym(sir.add), [
        x,
        sir.apply(sir.sym(sir.neg), [y])
      ]);
      expect(macsyma(expr), equals('x - y'));
    });

    test('macsyma div sugar', () {
      // Mul(x, Inv(y)) sugars to Div(x, y) → "x/y"
      final x = sir.sym('x');
      final y = sir.sym('y');
      final expr = sir.apply(sir.sym(sir.mul), [
        x,
        sir.apply(sir.sym(sir.inv), [y])
      ]);
      expect(macsyma(expr), equals('x/y'));
    });

    test('macsyma neg via minus one', () {
      // Mul(-1, x) sugars to Neg(x) → "-x"
      final x = sir.sym('x');
      final expr = sir.apply(sir.sym(sir.mul), [sir.intNode(-1), x]);
      expect(macsyma(expr), equals('-x'));
    });

    test('macsyma neg via minus one keeps long product flat', () {
      final x = sir.sym('x');
      final y = sir.sym('y');
      final expr = sir.apply(sir.sym(sir.mul), [sir.intNode(-1), x, y]);
      expect(macsyma(expr), equals('-x*y'));
    });

    test('macsyma add negative literal sugar', () {
      final y = sir.sym('y');
      final expr = sir.apply(sir.sym(sir.add), [sir.intNode(-5), y]);
      expect(macsyma(expr), equals('y - 5'));
    });

    test('macsyma mul neg arg sugar', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      final expr = sir.apply(sir.sym(sir.mul), [
        a,
        sir.apply(sir.sym(sir.neg), [b])
      ]);
      expect(macsyma(expr), equals('-(a*b)'));
    });

    test('macsyma add mul neg arg sugar', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      final c = sir.sym('c');
      final expr = sir.apply(sir.sym(sir.add), [
        a,
        sir.apply(sir.sym(sir.mul), [
          b,
          sir.apply(sir.sym(sir.neg), [c])
        ]),
      ]);
      expect(macsyma(expr), equals('a - b*c'));
    });

    // ---- MACSYMA dialect — containers ----

    test('macsyma list brackets', () {
      final expr = sir.apply(
          sir.sym(sir.list), [sir.intNode(1), sir.intNode(2), sir.intNode(3)]);
      expect(macsyma(expr), equals('[1, 2, 3]'));
    });

    test('macsyma empty list', () {
      final expr = sir.apply(sir.sym(sir.list), []);
      expect(macsyma(expr), equals('[]'));
    });

    // ---- MACSYMA dialect — function calls and name aliasing ----

    test('macsyma sin call', () {
      final x = sir.sym('x');
      expect(macsyma(sir.apply(sir.sym(sir.sin), [x])), equals('sin(x)'));
    });

    test('macsyma diff call', () {
      // D is aliased to "diff" in MACSYMA.
      final x = sir.sym('x');
      final expr = sir.apply(sir.sym(sir.d), [
        sir.apply(sir.sym(sir.pow), [x, sir.intNode(2)]),
        x
      ]);
      expect(macsyma(expr), equals('diff(x^2, x)'));
    });

    test('macsyma python parity function aliases', () {
      final x = sir.sym('x');
      final aliases = [
        ('Select', 'sublist(x)'),
        ('MakeList', 'makelist(x)'),
        ('Inverse', 'invert(x)'),
        ('RatSimplify', 'ratsimp(x)'),
        ('Apart', 'partfrac(x)'),
        ('TrigSimplify', 'trigsimp(x)'),
        ('TrigExpand', 'trigexpand(x)'),
        ('TrigReduce', 'trigreduce(x)'),
        ('Re', 'realpart(x)'),
        ('Im', 'imagpart(x)'),
        ('Arg', 'carg(x)'),
        ('RectForm', 'rectform(x)'),
        ('PolarForm', 'polarform(x)'),
        ('IsPrime', 'primep(x)'),
        ('NextPrime', 'next_prime(x)'),
        ('PrevPrime', 'prev_prime(x)'),
        ('FactorInteger', 'ifactor(x)'),
        ('Divisors', 'divisors(x)'),
        ('Totient', 'totient(x)'),
        ('MoebiusMu', 'moebius(x)'),
        ('JacobiSymbol', 'jacobi(x)'),
        ('ChineseRemainder', 'chinese(x)'),
        ('IntegerLength', 'numdigits(x)'),
      ];

      for (final alias in aliases) {
        expect(macsyma(sir.apply(sir.sym(alias.$1), [x])), equals(alias.$2));
      }
    });

    test('macsyma user function', () {
      final f = sir.sym('foo');
      final x = sir.sym('x');
      expect(macsyma(sir.apply(f, [x, sir.intNode(1)])), equals('foo(x, 1)'));
    });

    test('macsyma no arg call', () {
      final f = sir.sym('hello');
      expect(macsyma(sir.apply(f, [])), equals('hello()'));
    });

    // ---- MACSYMA dialect — comparison and explicit Sub / Div ----

    test('macsyma explicit sub', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      expect(macsyma(sir.apply(sir.sym(sir.sub), [a, b])), equals('a - b'));
    });

    test('macsyma explicit div', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      expect(macsyma(sir.apply(sir.sym(sir.div), [a, b])), equals('a/b'));
    });

    test('macsyma equal', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      expect(macsyma(sir.apply(sir.sym(sir.equal), [a, b])), equals('a = b'));
    });

    test('macsyma not equal', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      expect(
          macsyma(sir.apply(sir.sym(sir.notEqual), [a, b])), equals('a # b'));
    });

    test('macsyma less', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      expect(macsyma(sir.apply(sir.sym(sir.less), [a, b])), equals('a < b'));
    });

    test('macsyma greater', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      expect(macsyma(sir.apply(sir.sym(sir.greater), [a, b])), equals('a > b'));
    });

    // ---- MACSYMA dialect — nested expressions ----

    test('macsyma polynomial', () {
      // x^2 + 2*x + 1
      final x = sir.sym('x');
      final expr = sir.apply(sir.sym(sir.add), [
        sir.apply(sir.sym(sir.pow), [x, sir.intNode(2)]),
        sir.apply(sir.sym(sir.mul), [sir.intNode(2), x]),
        sir.intNode(1),
      ]);
      expect(macsyma(expr), equals('x^2 + 2*x + 1'));
    });

    test('macsyma diff compound arg', () {
      // diff(sin(x) + cos(x), x)
      final x = sir.sym('x');
      final inner = sir.apply(sir.sym(sir.add), [
        sir.apply(sir.sym(sir.sin), [x]),
        sir.apply(sir.sym(sir.cos), [x]),
      ]);
      final expr = sir.apply(sir.sym(sir.d), [inner, x]);
      expect(macsyma(expr), equals('diff(sin(x) + cos(x), x)'));
    });

    // ---- MACSYMA dialect — logical operators ----

    test('macsyma logical and', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      expect(macsyma(sir.apply(sir.sym(sir.and), [a, b])), equals('a and b'));
    });

    test('macsyma logical or', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      expect(macsyma(sir.apply(sir.sym(sir.or), [a, b])), equals('a or b'));
    });

    // ---- Mathematica dialect ----

    test('mathematica function call square brackets', () {
      final x = sir.sym('x');
      expect(mathematica(sir.apply(sir.sym(sir.sin), [x])), equals('Sin[x]'));
    });

    test('mathematica function keeps camel case', () {
      final x = sir.sym('x');
      expect(mathematica(sir.apply(sir.sym(sir.cos), [x])), equals('Cos[x]'));
    });

    test('mathematica list curly braces', () {
      final expr =
          sir.apply(sir.sym(sir.list), [sir.intNode(1), sir.intNode(2)]);
      expect(mathematica(expr), equals('{1, 2}'));
    });

    test('mathematica double equals', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      expect(
          mathematica(sir.apply(sir.sym(sir.equal), [a, b])), equals('a == b'));
    });

    test('mathematica not equal bang', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      expect(mathematica(sir.apply(sir.sym(sir.notEqual), [a, b])),
          equals('a != b'));
    });

    test('mathematica basic addition', () {
      final x = sir.sym('x');
      expect(mathematica(sir.apply(sir.sym(sir.add), [x, sir.intNode(1)])),
          equals('x + 1'));
    });

    test('mathematica user function camel', () {
      final f = sir.sym('Foo');
      final x = sir.sym('x');
      expect(mathematica(sir.apply(f, [x])), equals('Foo[x]'));
    });

    test('mathematica and or', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      expect(
          mathematica(sir.apply(sir.sym(sir.and), [a, b])), equals('a && b'));
      final c = sir.sym('a');
      final d = sir.sym('b');
      expect(mathematica(sir.apply(sir.sym(sir.or), [c, d])), equals('a || b'));
    });

    // ---- Maple dialect ----

    test('maple not equal uses angle brackets', () {
      final a = sir.sym('a');
      final b = sir.sym('b');
      expect(maple(sir.apply(sir.sym(sir.notEqual), [a, b])), equals('a <> b'));
    });

    test('maple other operators same as macsyma', () {
      final x = sir.sym('x');
      final y = sir.sym('y');
      expect(maple(sir.apply(sir.sym(sir.add), [x, y])), equals('x + y'));
      final a = sir.sym('a');
      final b = sir.sym('b');
      expect(maple(sir.apply(sir.sym(sir.equal), [a, b])), equals('a = b'));
    });

    test('maple sin lowercase', () {
      final x = sir.sym('x');
      expect(maple(sir.apply(sir.sym(sir.sin), [x])), equals('sin(x)'));
    });

    test('maple list square brackets', () {
      final expr =
          sir.apply(sir.sym(sir.list), [sir.intNode(1), sir.intNode(2)]);
      expect(maple(expr), equals('[1, 2]'));
    });

    // ---- Lisp format_lisp ----

    test('lisp integer', () {
      expect(formatLisp(sir.intNode(5)), equals('5'));
    });

    test('lisp rational', () {
      expect(formatLisp(sir.RationalNode(3, 4)), equals('3/4'));
    });

    test('lisp float', () {
      expect(formatLisp(sir.flt(2.5)), equals('2.5'));
    });

    test('lisp string', () {
      expect(formatLisp(sir.strNode('hi')), equals('"hi"'));
    });

    test('lisp symbol', () {
      expect(formatLisp(sir.sym('x')), equals('x'));
    });

    test('lisp simple apply', () {
      final expr = sir.apply(sir.sym(sir.add), [sir.sym('x'), sir.intNode(1)]);
      expect(formatLisp(expr), equals('(Add x 1)'));
    });

    test('lisp nested apply', () {
      // Add(2, Mul(3, x)) → "(Add 2 (Mul 3 x))"
      final x = sir.sym('x');
      final expr = sir.apply(sir.sym(sir.add), [
        sir.intNode(2),
        sir.apply(sir.sym(sir.mul), [sir.intNode(3), x])
      ]);
      expect(formatLisp(expr), equals('(Add 2 (Mul 3 x))'));
    });

    test('lisp pow prefix no infix', () {
      // Pow stays prefix in Lisp mode — no `^`.
      final x = sir.sym('x');
      final expr = sir.apply(sir.sym(sir.pow), [x, sir.intNode(2)]);
      expect(formatLisp(expr), equals('(Pow x 2)'));
    });

    test('lisp no arg apply', () {
      // Zero-arg call: "(Now)"
      final expr = sir.apply(sir.sym('Now'), []);
      expect(formatLisp(expr), equals('(Now)'));
    });

    // ---- Custom head formatter registration ----

    test('register custom head formatter', () {
      // Register a formatter for "Matrix" and verify it is used.
      registerHeadFormatter('Matrix', (node, dialect, fmt) {
        final rows = <String>[];
        for (final row in node.args) {
          if (row is sir.ApplyNode) {
            final cells = row.apply.args.map(fmt).toList();
            rows.add('[${cells.join(', ')}]');
          } else {
            rows.add(fmt(row));
          }
        }
        return 'matrix(${rows.join(', ')})';
      });

      final row1 =
          sir.apply(sir.sym(sir.list), [sir.intNode(1), sir.intNode(2)]);
      final row2 =
          sir.apply(sir.sym(sir.list), [sir.intNode(3), sir.intNode(4)]);
      final m = sir.apply(sir.sym('Matrix'), [row1, row2]);

      final result = macsyma(m);
      unregisterHeadFormatter('Matrix'); // clean up before asserting
      expect(result, equals('matrix([1, 2], [3, 4])'));
    });

    test('unregister clears formatter', () {
      // After unregistering, the head falls back to function-call form.
      //
      // The formatter registry is process-global and Rust runs tests on parallel
      // threads, so this test must use a head name that no other test formats.
      // It used "Foo", which `mathematica_user_function_camel` also formats: when
      // that test ran between the register and unregister calls it saw "CUSTOM"
      // instead of "Foo[x]" (about 3% of runs).
      const probe = 'UnregisterProbeHead';
      registerHeadFormatter(probe, (node, dialect, fmt) => 'CUSTOM');
      unregisterHeadFormatter(probe);

      final expr = sir.apply(sir.sym(probe), [sir.intNode(1)]);
      expect(macsyma(expr), equals('UnregisterProbeHead(1)'));
    });

    test('custom dialect by overriding binary ops', () {
      // A custom dialect struct that spells Add as " plus ".
      final expr = sir.apply(sir.sym(sir.add), [sir.sym('a'), sir.sym('b')]);
      expect(pretty(expr, const VerboseDialect()), equals('a plus b'));
    });

    // ---- 2D box layout ----

    test('box atom geometry', () {
      final b = atom('xy');
      expect(b.width(), equals(2));
      expect(b.height(), equals(1));
      expect(b.baseline, equals(0));
      expect(b.render(), equals('xy'));
    });

    test('box pad width alignment', () {
      expect(atom('x').padWidth(5, Align.center).lines[0], equals('  x  '));
      expect(atom('x').padWidth(4, Align.left).lines[0], equals('x   '));
      expect(atom('x').padWidth(4, Align.right).lines[0], equals('   x'));
    });

    test('hbox aligns baselines', () {
      final tall = LayoutBox([' n ', '───', ' d '], 1);
      final b = hbox([atom('x'), atom(' + '), tall], '');
      expect(b.baseline, equals(1));
      expect(b.render(), equals('     n \nx + ───\n     d '));
    });

    test('vbox centers rows', () {
      final b = vbox([atom('wide'), atom('x')]);
      expect(b.width(), equals(4));
      expect(b.height(), equals(2));
      expect(b.lines[1], equals(' x  '));
    });

    test('pretty 2d division fraction rows and bar', () {
      final expr =
          sir.apply(sir.sym(sir.div), [sir.intNode(1), sir.intNode(2)]);
      expect(pretty2d(expr, const MacsymaDialect()), equals(' 1 \n───\n 2 '));
    });

    test('pretty 2d power places exponent above base', () {
      final expr = sir.apply(sir.sym(sir.pow), [sir.sym('x'), sir.intNode(2)]);
      expect(pretty2d(expr, const MacsymaDialect()), equals(' 2\nx '));
    });

    test('pretty 2d sqrt has radical and overline', () {
      final expr = sir.apply(sir.sym(sir.sqrt), [sir.sym('x')]);
      expect(
          pretty2d(expr, const MacsymaDialect()), equals('  ┌───┐\n√ │ x │'));
    });

    test('pretty 2d nested fraction expands height', () {
      final inner = sir.apply(sir.sym(sir.div), [sir.sym('y'), sir.intNode(2)]);
      final expr = sir.apply(sir.sym(sir.div), [sir.sym('x'), inner]);
      expect(pretty2d(expr, const MacsymaDialect()),
          equals('  x  \n─────\n  y  \n ─── \n  2  '));
    });

    test('pretty 2d infix and lists use box layout', () {
      final frac =
          sir.apply(sir.sym(sir.div), [sir.intNode(1), sir.intNode(2)]);
      final expr = sir.apply(sir.sym(sir.list), [
        sir.apply(sir.sym(sir.add), [sir.sym('x'), frac]),
        sir.apply(sir.sym(sir.mul), [sir.sym('y'), sir.intNode(3)]),
      ]);
      expect(pretty2d(expr, const MacsymaDialect()),
          equals('      1       \n[x + ───, y*3]\n      2       '));
    });

    test('pretty 2d neg and sub match rust sugar', () {
      final expr = sir.apply(sir.sym(sir.add), [
        sir.sym('x'),
        sir.apply(sir.sym(sir.neg), [sir.sym('y')])
      ]);
      expect(pretty2d(expr, const MacsymaDialect()), equals('x - y'));
    });

    test('pretty 2d falls back to linear call', () {
      final expr = sir.apply(sir.sym('MNewton'), [
        sir.apply(sir.sym(sir.sub), [sir.sym('x'), sir.intNode(2)]),
        sir.sym('x'),
      ]);
      expect(
          pretty2d(expr, const MacsymaDialect()), equals('MNewton(x - 2, x)'));
    });

    test('pretty 2d leaves linear pretty unchanged', () {
      final expr =
          sir.apply(sir.sym(sir.div), [sir.intNode(1), sir.intNode(2)]);
      expect(pretty(expr, const MacsymaDialect()), equals('1/2'));
    });
  });
}

/// A custom dialect that spells Add as " plus " (mirror of the
/// reference test's `VerboseDialect`).
class VerboseDialect implements Dialect {
  const VerboseDialect();

  @override
  String name() => 'verbose';

  @override
  String formatInteger(int v) => v.toString();

  @override
  String formatRational(int n, int d) => '$n/$d';

  @override
  String formatFloat(double v) => '$v';

  @override
  String formatString(String s) => '"$s"';

  @override
  String formatSymbol(String n) => n;

  @override
  String? binaryOp(String head) =>
      head == 'Add' ? ' plus ' : defaultBinaryOp(head);

  @override
  String? unaryOp(String head) => defaultUnaryOp(head);

  @override
  String functionName(String head) => defaultFunctionName(head);

  @override
  (String, String) listBrackets() => ('[', ']');

  @override
  (String, String) callBrackets() => ('(', ')');

  @override
  int precedence(String head) => defaultPrecedence(head);

  @override
  bool isRightAssociative(String head) => head == 'Pow';

  @override
  sir.IRNode? trySugar(sir.IRApply node) => null;
}
