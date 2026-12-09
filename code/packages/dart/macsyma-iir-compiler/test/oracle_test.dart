/// Oracle/golden test (macsyma-iir-vm.md §7): the SAME Macsyma
/// source, compiled with [compileSource], run on `macsyma_vm`, read
/// back into an [sir.IRNode], and rendered through a faithful port of
/// the same `cas_pretty_printer::pretty` + `MacsymaDialect` call the
/// native runtime uses — then diffed against the expected text.
///
/// The reference also re-validates each `expected` literal against a
/// live `macsyma-runtime` session; that half tests another crate (no
/// Dart lane exists for it), so it is dropped here and the `expected`
/// literals — verified in Rust — stand as the contract. Only the LAST
/// statement's value is diffed: `lower_file` discards every earlier
/// statement's result.
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_macsyma_iir_compiler/macsyma_iir_compiler.dart';
import 'package:coding_adventures_macsyma_vm/macsyma_vm.dart';
import 'package:coding_adventures_symbolic_ir/symbolic_ir.dart' as sir;
import 'package:test/test.dart';

/// One oracle corpus entry.
class _Case {
  const _Case(
      {required this.name, required this.source, required this.expected});

  final String name;

  /// The WHOLE program, byte-for-byte identical on both sides.
  final String source;
  final String expected;
}

const _corpus = [
  // --- Literal arithmetic: precedence, chains, unary, grouping. ---
  _Case(name: 'integer_literal', source: '42\$\n', expected: '42'),
  _Case(name: 'simple_addition', source: '2 + 3\$\n', expected: '5'),
  _Case(name: 'precedence', source: '2 + 3 * 4\$\n', expected: '14'),
  _Case(
      name: 'left_associative_chain',
      source: '1 + 2 + 3 + 4\$\n',
      expected: '10'),
  _Case(name: 'unary_minus_leaf', source: '-5 + 3\$\n', expected: '-2'),
  _Case(name: 'unary_minus_compound', source: '-(5 + 3)\$\n', expected: '-8'),
  _Case(name: 'unary_plus_is_noop', source: '+5\$\n', expected: '5'),
  _Case(
      name: 'grouping_overrides_precedence',
      source: '(2 + 3) * 4\$\n',
      expected: '20'),
  _Case(name: 'exact_integer_division', source: '20 / 4\$\n', expected: '5'),
  _Case(
      name: 'negative_literal_exact_division',
      source: '-4 / 2\$\n',
      expected: '-2'),
  // --- Assignment: binding, reference, re-assignment threading, and
  // multiple independent variables in one program. ---
  _Case(
      name: 'assignment_and_reference',
      source: 'x: 3\$\nx + 1\$\n',
      expected: '4'),
  _Case(
      name: 'reassignment_threading',
      source: 'x: 3\$\nx: x + 1\$\nx\$\n',
      expected: '4'),
  _Case(
      name: 'two_independent_variables',
      source: 'a: 2\$\nb: 3\$\na * b\$\n',
      expected: '6'),
  // --- Unevaluated symbolic expressions: a free symbol alone, and
  // every arithmetic head with a symbolic operand (Add/Sub/Mul/Div/Neg
  // via `inert_apply`). ---
  _Case(name: 'free_symbol_alone', source: 'x\$\n', expected: 'x'),
  _Case(name: 'free_symbol_addition', source: 'x + y\$\n', expected: 'x + y'),
  _Case(
      name: 'mixed_concrete_and_symbolic_multiplication',
      source: '2 * x\$\n',
      expected: '2*x'),
  _Case(name: 'symbolic_subtraction', source: 'x - y\$\n', expected: 'x - y'),
  _Case(
      name: 'symbolic_division_stays_unevaluated',
      source: 'x / y\$\n',
      expected: 'x/y'),
  _Case(name: 'negation_of_a_free_symbol', source: '-x\$\n', expected: '-x'),
  _Case(
      name: 'chained_symbolic_addition_nests_left_associatively',
      // (x + y) + z — `combine` builds a nested inert Apply once the
      // running result is no longer concrete, exercising `readBack`'s
      // own recursion into a symbolic *argument* (not just a symbolic
      // leaf).
      source: 'x + y + z\$\n',
      expected: 'x + y + z'),
  _Case(
      name: 'assigned_value_used_inside_a_symbolic_expression',
      // x is bound (concrete) but y is free: the whole expression stays
      // symbolic, with x's *value* substituted in, not the name "x".
      source: 'x: 2\$\nx + y\$\n',
      expected: '2 + y'),
];

/// Compiled path: `compileSource` → `macsyma_vm::run` → [readBack] →
/// the same `pretty` call the native runtime uses.
String _compiled(String name, String source) {
  final module = compileSource(source, 'oracle');
  final value = run(module);
  return prettyMacsyma(readBack(value));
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

// ---------------------------------------------------------------------------
// Faithful port of `cas_pretty_printer::pretty` with `MacsymaDialect`
// (test scaffolding). Covers every `IRNode` shape; the head-formatter
// registry step is skipped (nothing is registered in the oracle
// context, so it can never fire).
// ---------------------------------------------------------------------------

/// Render an [sir.IRNode] the way a Macsyma session echoes it.
String prettyMacsyma(sir.IRNode node) => _formatNode(node, 0);

const _precOr = 10;
const _precAnd = 20;
const _precNot = 25;
const _precCmp = 30;
const _precAdd = 40;
const _precMul = 50;
const _precNeg = 55;
const _precPow = 60;
const _precCall = 70;
const _precAtom = 100;

String _formatNode(sir.IRNode node, int minPrec) {
  switch (node) {
    case sir.IntegerNode(:final value):
      final text = value.toString();
      return value < 0 && minPrec > 0 ? '($text)' : text;
    case sir.RationalNode(:final numer, :final denom):
      final text = '$numer/$denom';
      return (numer < 0 || text.contains('/')) && minPrec > 0
          ? '($text)'
          : text;
    case sir.FloatNode(:final value):
      // Dart's own rendering: it agrees with Rust's `{:?}` on the
      // pinned `1.5`, and the oracle corpus never produces a float
      // (v0 has no float representation at all).
      final text = '$value';
      return value < 0.0 && minPrec > 0 ? '($text)' : text;
    case sir.StrNode(:final value):
      return '"$value"';
    case sir.SymbolNode(:final name):
      return name == 'ImaginaryUnit' ? '%i' : name;
    case sir.ApplyNode(:final apply):
      return _formatApply(apply, minPrec);
  }
}

String _formatApply(sir.IRApply node, int minPrec) {
  final sugared = _macsymaSugar(node);
  if (sugared != null) {
    return _formatNode(sugared, minPrec);
  }

  final head = node.head;
  final headName = head is sir.SymbolNode ? head.name : null;

  if (headName == sir.list) {
    return '[${node.args.map((a) => _formatNode(a, 0)).join(', ')}]';
  }

  if (headName != null && node.args.length == 1) {
    final op = _unaryOp(headName);
    if (op != null) {
      final prec = _precedence(headName);
      final inner = _formatNode(node.args[0], prec);
      return _wrapIfNeeded('$op$inner', prec, minPrec);
    }
  }

  if (headName != null && node.args.length >= 2) {
    final op = _binaryOp(headName);
    if (op != null) {
      final prec = _precedence(headName);
      final rightAssoc = headName == sir.pow;
      final n = node.args.length;
      final parts = <String>[];
      for (var i = 0; i < n; i++) {
        final childPrec = (rightAssoc && i < n - 1) || (!rightAssoc && i > 0)
            ? prec + 1
            : prec;
        parts.add(_formatNode(node.args[i], childPrec));
      }
      return _wrapIfNeeded(parts.join(op), prec, minPrec);
    }
  }

  final name = head is sir.SymbolNode
      ? _functionName(head.name)
      : _formatNode(head, _precAtom);
  final args = node.args.map((a) => _formatNode(a, 0)).join(', ');
  return '$name($args)';
}

String _wrapIfNeeded(String text, int prec, int minPrec) =>
    prec < minPrec ? '($text)' : text;

/// MACSYMA surface-sugar rewrites, applied before the walker
/// dispatches (and recursively, via [_formatNode]).
sir.IRNode? _macsymaSugar(sir.IRApply node) {
  final head = node.head;
  if (head is! sir.SymbolNode) {
    return null;
  }
  final headName = head.name;

  // Rule 1: Mul(-1, x) → Neg(x); Mul(-1, x, y, …) → Mul(Neg(x), y, …).
  if (headName == sir.mul && node.args.length >= 2) {
    final first = node.args[0];
    if (first is sir.IntegerNode && first.value == -1) {
      final rest = node.args.sublist(1);
      if (rest.length == 1) {
        return sir.apply(sir.sym(sir.neg), rest);
      }
      return sir.apply(sir.sym(sir.mul), [
        sir.apply(sir.sym(sir.neg), [rest.first]),
        ...rest.sublist(1)
      ]);
    }
  }

  // Rule 2: Add(a, Neg(b)) → Sub(a, b); Add(a, Mul(b, Neg(c))) →
  // Sub(a, Mul(b, c)); Add(-n, y) → Sub(y, n). 2-arg case only.
  if (headName == sir.add && node.args.length == 2) {
    final a = node.args[0];
    final b = node.args[1];
    sir.IRNode bEffective = b;
    if (b is sir.ApplyNode) {
      bEffective = _macsymaSugar(b.apply) ?? b;
    }
    if (bEffective is sir.ApplyNode &&
        bEffective.apply.head is sir.SymbolNode &&
        (bEffective.apply.head as sir.SymbolNode).name == sir.neg &&
        bEffective.apply.args.length == 1) {
      return sir.apply(sir.sym(sir.sub), [a, bEffective.apply.args[0]]);
    }
    if (a is sir.IntegerNode && a.value < 0) {
      return sir.apply(sir.sym(sir.sub), [b, sir.intNode(-a.value)]);
    }
  }

  // Rule 3: Mul(a, Inv(b)) → Div(a, b); Mul(a, Neg(b)) →
  // Neg(Mul(a, b)). 2-arg case only.
  if (headName == sir.mul && node.args.length == 2) {
    final b = node.args[1];
    if (b is sir.ApplyNode &&
        b.apply.head is sir.SymbolNode &&
        b.apply.args.length == 1) {
      final bHead = (b.apply.head as sir.SymbolNode).name;
      if (bHead == sir.inv) {
        return sir.apply(sir.sym(sir.div), [node.args[0], b.apply.args[0]]);
      }
      if (bHead == sir.neg) {
        return sir.apply(sir.sym(sir.neg), [
          sir.apply(sir.sym(sir.mul), [node.args[0], b.apply.args[0]])
        ]);
      }
    }
  }

  return null;
}

String? _binaryOp(String headName) {
  switch (headName) {
    case sir.add:
      return ' + ';
    case sir.sub:
      return ' - ';
    case sir.mul:
      return '*';
    case sir.div:
      return '/';
    case sir.pow:
      return '^';
    case 'Or':
      return ' or ';
    case 'And':
      return ' and ';
    case 'Equal':
      return ' = ';
    case 'NotEqual':
      return ' # ';
    case 'Less':
      return ' < ';
    case 'Greater':
      return ' > ';
    case 'LessEqual':
      return ' <= ';
    case 'GreaterEqual':
      return ' >= ';
    default:
      return null;
  }
}

String? _unaryOp(String headName) {
  switch (headName) {
    case sir.neg:
      return '-';
    case 'Not':
      return 'not ';
    default:
      return null;
  }
}

int _precedence(String headName) {
  switch (headName) {
    case 'Or':
      return _precOr;
    case 'And':
      return _precAnd;
    case 'Not':
      return _precNot;
    case 'Equal':
    case 'NotEqual':
    case 'Less':
    case 'Greater':
    case 'LessEqual':
    case 'GreaterEqual':
      return _precCmp;
    case sir.add:
    case sir.sub:
      return _precAdd;
    case sir.mul:
    case sir.div:
      return _precMul;
    case sir.neg:
      return _precNeg;
    case sir.pow:
      return _precPow;
    default:
      return _precCall;
  }
}

String _functionName(String headName) {
  switch (headName) {
    case 'Select':
      return 'sublist';
    case 'MakeList':
      return 'makelist';
    case 'Inverse':
      return 'invert';
    case 'RatSimplify':
      return 'ratsimp';
    case 'Apart':
      return 'partfrac';
    case 'TrigSimplify':
      return 'trigsimp';
    case 'TrigExpand':
      return 'trigexpand';
    case 'TrigReduce':
      return 'trigreduce';
    case 'Re':
      return 'realpart';
    case 'Im':
      return 'imagpart';
    case 'Arg':
      return 'carg';
    case 'RectForm':
      return 'rectform';
    case 'PolarForm':
      return 'polarform';
    case 'IsPrime':
      return 'primep';
    case 'NextPrime':
      return 'next_prime';
    case 'PrevPrime':
      return 'prev_prime';
    case 'FactorInteger':
      return 'ifactor';
    case 'Divisors':
      return 'divisors';
    case 'Totient':
      return 'totient';
    case 'MoebiusMu':
      return 'moebius';
    case 'JacobiSymbol':
      return 'jacobi';
    case 'ChineseRemainder':
      return 'chinese';
    case 'IntegerLength':
      return 'numdigits';
    default:
      return _defaultFunctionName(headName);
  }
}

String _defaultFunctionName(String headName) {
  switch (headName) {
    case 'Sin':
      return 'sin';
    case 'Cos':
      return 'cos';
    case 'Tan':
      return 'tan';
    case 'Exp':
      return 'exp';
    case 'Log':
      return 'log';
    case 'Sqrt':
      return 'sqrt';
    case 'Abs':
      return 'abs';
    case 'Asin':
      return 'asin';
    case 'Acos':
      return 'acos';
    case 'Atan':
      return 'atan';
    case 'Sinh':
      return 'sinh';
    case 'Cosh':
      return 'cosh';
    case 'Tanh':
      return 'tanh';
    case 'Asinh':
      return 'asinh';
    case 'Acosh':
      return 'acosh';
    case 'Atanh':
      return 'atanh';
    case 'D':
      return 'diff';
    case 'Integrate':
      return 'integrate';
    case 'Simplify':
      return 'simplify';
    case 'Expand':
      return 'expand';
    case 'Factor':
      return 'factor';
    case 'Subst':
      return 'subst';
    case 'Solve':
      return 'solve';
    case 'Limit':
      return 'limit';
    case 'Taylor':
      return 'taylor';
    case 'Length':
      return 'length';
    case 'First':
      return 'first';
    case 'Rest':
      return 'rest';
    case 'Map':
      return 'map';
    case 'Apply':
      return 'apply';
    default:
      return headName;
  }
}

void main() {
  group('oracle', () {
    test('corpus matches native macsyma runtime', () {
      final failures = <String>[];

      for (final c in _corpus) {
        final got = _compiled(c.name, c.source);
        if (got != c.expected) {
          failures.add(
              '${c.name}: macsyma-iir-compiler -> macsyma-vm disagrees with the macsyma-runtime ground truth (got $got, expected ${c.expected})');
        }
      }

      expect(failures, isEmpty,
          reason: 'oracle corpus mismatches '
              '(${failures.length} of ${_corpus.length}):\n${failures.join('\n')}');
    });
  });
}
