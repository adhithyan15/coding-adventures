/// Oracle/golden test: the SAME Axiom source, compiled with
/// [compileSource], run on `axiom_vm`, read back into an [IRNode],
/// and rendered through a port of `axiom-runtime`'s own
/// `print_axiom` — then diffed against the expected text.
///
/// The reference also re-validates each `expected` literal against a
/// live `axiom-runtime` session; that half tests another crate (no
/// Dart lane exists for it), so it is dropped here and the
/// `expected` literals — verified in Rust — stand as the contract.
/// Domain suffixes never arise: the compiled pipeline has no domain
/// concept, exactly like the reference's stripped comparison.
library;

import 'package:coding_adventures_axiom_iir_compiler/axiom_iir_compiler.dart';
import 'package:coding_adventures_axiom_vm/axiom_vm.dart';
import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;
import 'package:test/test.dart';

/// One oracle corpus entry.
class _Case {
  const _Case(
      {required this.name, required this.source, required this.expected});

  final String name;

  /// The WHOLE program — exactly one expression.
  final String source;
  final String expected;
}

const _corpus = [
  // --- Literal arithmetic: precedence, chains, unary, grouping. ---
  _Case(name: 'integer_literal', source: '42', expected: '42'),
  _Case(name: 'simple_addition', source: '2 + 3', expected: '5'),
  _Case(name: 'precedence', source: '2 + 3 * 4', expected: '14'),
  _Case(
      name: 'left_associative_chain', source: '1 + 2 + 3 + 4', expected: '10'),
  _Case(name: 'unary_minus_leaf', source: '-5 + 3', expected: '-2'),
  _Case(name: 'unary_minus_compound', source: '-(5 + 3)', expected: '-8'),
  _Case(
      name: 'grouping_overrides_precedence',
      source: '(2 + 3) * 4',
      expected: '20'),
  _Case(name: 'exact_integer_division', source: '20 / 4', expected: '5'),
  _Case(
      name: 'negative_literal_exact_division',
      source: '-4 / 2',
      expected: '-2'),
  // --- Assignment: returns the assigned value (no reference case is
  // expressible). ---
  _Case(
      name: 'assignment_returns_the_assigned_value',
      source: 'x := 3',
      expected: '3'),
  _Case(
      name: 'assignment_with_an_arithmetic_rhs',
      source: 'x := 2 + 3',
      expected: '5'),
  // --- Unevaluated symbolic expressions: a free symbol alone, and
  // every arithmetic head with a symbolic operand. ---
  _Case(name: 'free_symbol_alone', source: 'x', expected: 'x'),
  _Case(name: 'free_symbol_addition', source: 'x + y', expected: 'x + y'),
  _Case(
      name: 'mixed_concrete_and_symbolic_multiplication',
      source: '2 * x',
      expected: '2*x'),
  _Case(name: 'symbolic_subtraction', source: 'x - y', expected: 'x - y'),
  _Case(
      name: 'symbolic_division_stays_unevaluated',
      source: 'x / y',
      expected: 'x/y'),
  _Case(name: 'negation_of_a_free_symbol', source: '-x', expected: '-x'),
  _Case(
      name: 'chained_symbolic_addition_nests_left_associatively',
      source: 'x + y + z',
      expected: 'x + y + z'),
];

/// Compiled path: `compile_source` → `axiom_vm::run` → [readBack] →
/// the same `print_axiom` function the native runtime uses.
String _compiled(String name, String source) {
  final module = compileSource(source, 'oracle');
  final value = run(module);
  return printAxiom(readBack(value));
}

/// Rebuild the [sir.IRNode] a [LispyValue] represents — the mirror
/// image of the compiler's own inert-`Apply`/`emit_int`/`emit_symbol`.
/// Plain recursion is appropriate here: test-only code over a small,
/// hand-authored corpus.
sir.IRNode readBack(LispyValue v) {
  final n = v.asInt();
  if (n != null) {
    return sir.intNode(n);
  }
  final s = v.asSymbol();
  if (s != null) {
    final name = nameOf(s);
    if (name == null) {
      throw StateError('interned symbol has no name');
    }
    return sir.sym(name);
  }
  // Otherwise `v` must be the inert-Apply cons shape: (head . arglist).
  final head = readBack(builtins.car([v]));
  if (head is! sir.SymbolNode) {
    throw StateError('expected a symbol head, got $head');
  }
  var rest = builtins.cdr([v]);
  final args = <sir.IRNode>[];
  while (!rest.isNil()) {
    args.add(readBack(builtins.car([rest])));
    rest = builtins.cdr([rest]);
  }
  return sir.apply(sir.sym(head.name), args);
}

/// Render an [sir.IRNode] the way an Axiom session echoes it: infix
/// arithmetic, Axiom's own `~=` spelling, `[a, b, c]` lists, and
/// lowercase booleans. A faithful port of
/// `axiom-runtime::print_axiom` (test scaffolding).
///
/// Floats use Dart's own rendering: it agrees with Rust's `{:?}` on
/// the pinned `1.5`, and the oracle corpus never produces a float.
String printAxiom(sir.IRNode node) => _printAt(node, _precLowest);

const _precLowest = 0;
const _precCmp = 1;
const _precAdd = 2;
const _precMul = 3;
const _precNeg = 4;
const _precPow = 5;
const _precAtom = 6;

String _printAt(sir.IRNode node, int parentPrec) {
  final (text, prec) = _render(node);
  return prec < parentPrec ? '($text)' : text;
}

(String, int) _render(sir.IRNode node) {
  switch (node) {
    case sir.IntegerNode(:final value):
      return (value.toString(), _precAtom);
    case sir.FloatNode(:final value):
      return ('$value', _precAtom);
    case sir.RationalNode(:final numer, :final denom):
      return ('$numer/$denom', _precMul);
    case sir.StrNode(:final value):
      return ('"$value"', _precAtom);
    case sir.SymbolNode(:final name) when name == 'True':
      return ('true', _precAtom);
    case sir.SymbolNode(:final name) when name == 'False':
      return ('false', _precAtom);
    case sir.SymbolNode(:final name):
      return (name, _precAtom);
    case sir.ApplyNode(:final apply):
      return _renderApply(apply);
  }
}

(String, int) _renderApply(sir.IRApply app) {
  final head = app.head;
  final headName = head is sir.SymbolNode ? head.name : null;
  final args = app.args;

  if (headName != null) {
    final infix = _infixBinary(headName);
    if (infix != null && args.length == 2) {
      final l = _printAt(args[0], infix.$2);
      final r = _printAt(args[1], infix.$2);
      return ('$l${infix.$1}$r', infix.$2);
    }
    if (headName == sir.pow && args.length == 2) {
      final base = _printAt(args[0], _precPow + 1);
      final exp = _printAt(args[1], _precNeg);
      return ('$base^$exp', _precPow);
    }
    if (headName == sir.neg && args.length == 1) {
      final inner = _printAt(args[0], _precNeg);
      return ('-$inner', _precNeg);
    }
    if (headName == sir.list) {
      final parts = args.map(printAxiom).join(', ');
      return ('[$parts]', _precAtom);
    }
    final parts = args.map(printAxiom).join(', ');
    return ('$headName($parts)', _precAtom);
  }

  final headText = _printAt(app.head, _precAtom);
  final parts = args.map(printAxiom).join(', ');
  return ('$headText($parts)', _precAtom);
}

/// Binary infix arithmetic/comparison operators — (surface,
/// precedence). Axiom's own not-equal spelling is `~=` (NOT Maple's
/// `<>`, NOT Wolfram's `!=`).
(String, int)? _infixBinary(String name) {
  switch (name) {
    case sir.add:
      return (' + ', _precAdd);
    case sir.sub:
      return (' - ', _precAdd);
    case sir.mul:
      return ('*', _precMul);
    case sir.div:
      return ('/', _precMul);
    case sir.equal:
      return (' = ', _precCmp);
    case sir.notEqual:
      return (' ~= ', _precCmp);
    case sir.less:
      return (' < ', _precCmp);
    case sir.greater:
      return (' > ', _precCmp);
    case sir.lessEqual:
      return (' <= ', _precCmp);
    case sir.greaterEqual:
      return (' >= ', _precCmp);
    default:
      return null;
  }
}

void main() {
  group('oracle', () {
    test('corpus matches native axiom runtime', () {
      final failures = <String>[];

      for (final c in _corpus) {
        final got = _compiled(c.name, c.source);
        if (got != c.expected) {
          failures.add(
              '${c.name}: axiom-iir-compiler -> axiom-vm disagrees with the axiom-runtime ground truth (got $got, expected ${c.expected})');
        }
      }

      expect(failures, isEmpty,
          reason: 'oracle corpus mismatches '
              '(${failures.length} of ${_corpus.length}):\n'
              '${failures.join('\n')}');
    });
  });

  group('printAxiom scaffolding', () {
    test('atoms print bare', () {
      expect(printAxiom(sir.intNode(42)), equals('42'));
      expect(printAxiom(sir.flt(1.5)), equals('1.5'));
      expect(printAxiom(sir.rat(1, 3)), equals('1/3'));
      expect(printAxiom(sir.sym('x')), equals('x'));
      expect(printAxiom(sir.strNode('hi')), equals('"hi"'));
    });

    test('booleans print lowercase', () {
      expect(printAxiom(sir.sym('True')), equals('true'));
      expect(printAxiom(sir.sym('False')), equals('false'));
    });

    test('arithmetic prints infix', () {
      expect(
          printAxiom(
              sir.apply(sir.sym(sir.add), [sir.sym('x'), sir.intNode(1)])),
          equals('x + 1'));
      expect(
          printAxiom(
              sir.apply(sir.sym(sir.mul), [sir.sym('x'), sir.intNode(2)])),
          equals('x*2'));
    });

    test('precedence forces parens on the looser child', () {
      final e = sir.apply(sir.sym(sir.mul), [
        sir.apply(sir.sym(sir.add), [sir.sym('a'), sir.sym('b')]),
        sir.sym('c'),
      ]);
      expect(printAxiom(e), equals('(a + b)*c'));
    });

    test('power prints caret right associative', () {
      final e = sir.apply(sir.sym(sir.pow), [
        sir.sym('a'),
        sir.apply(sir.sym(sir.pow), [sir.sym('b'), sir.sym('c')]),
      ]);
      expect(printAxiom(e), equals('a^b^c'));
    });

    test('negation prints prefix', () {
      expect(printAxiom(sir.apply(sir.sym(sir.neg), [sir.sym('x')])),
          equals('-x'));
    });

    test('not equal prints the axiom spelling', () {
      expect(
          printAxiom(
              sir.apply(sir.sym(sir.notEqual), [sir.sym('a'), sir.sym('b')])),
          equals('a ~= b'));
    });

    test('list prints bracketed', () {
      expect(
          printAxiom(sir.apply(sir.sym(sir.list),
              [sir.intNode(1), sir.intNode(2), sir.intNode(3)])),
          equals('[1, 2, 3]'));
      expect(printAxiom(sir.apply(sir.sym(sir.list), [])), equals('[]'));
    });

    test('user function call prints as typed', () {
      expect(printAxiom(sir.apply(sir.sym('f'), [sir.sym('x'), sir.sym('y')])),
          equals('f(x, y)'));
    });
  });
}
