/// Oracle/golden test (reduce-iir-vm.md): the SAME Reduce source,
/// compiled with [compileSource], run on `reduce_vm`, read back
/// into an [sir.IRNode], and rendered through a faithful port of
/// the same `reduce-runtime` `print_reduce` function the native
/// runtime uses — then diffed against the expected text.
///
/// The reference also re-validates each `expected` literal against
/// a live `reduce-runtime` session; that half tests another crate
/// (no Dart lane exists for it), so it is dropped here and the
/// `expected` literals — verified in Rust — stand as the contract.
/// Only the LAST statement's value is diffed: `lower_file`
/// discards every earlier statement's result.
library;

import 'package:coding_adventures_reduce_iir_compiler/reduce_iir_compiler.dart';
import 'package:coding_adventures_reduce_vm/reduce_vm.dart';
import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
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
  _Case(name: 'integer_literal', source: '42;\n', expected: '42'),
  _Case(name: 'simple_addition', source: '2 + 3;\n', expected: '5'),
  _Case(name: 'precedence', source: '2 + 3 * 4;\n', expected: '14'),
  _Case(
      name: 'left_associative_chain',
      source: '1 + 2 + 3 + 4;\n',
      expected: '10'),
  _Case(name: 'unary_minus_leaf', source: '-5 + 3;\n', expected: '-2'),
  _Case(name: 'unary_minus_compound', source: '-(5 + 3);\n', expected: '-8'),
  _Case(
      name: 'grouping_overrides_precedence',
      source: '(2 + 3) * 4;\n',
      expected: '20'),
  _Case(name: 'exact_integer_division', source: '20 / 4;\n', expected: '5'),
  _Case(
      name: 'negative_literal_exact_division',
      source: '-4 / 2;\n',
      expected: '-2'),
  // --- Assignment: binding, reference, re-assignment threading, and
  // multiple independent variables in one program. ---
  _Case(
      name: 'assignment_and_reference',
      source: 'x := 3;\nx + 1;\n',
      expected: '4'),
  _Case(
      name: 'reassignment_threading',
      source: 'x := 3;\nx := x + 1;\nx;\n',
      expected: '4'),
  _Case(
      name: 'two_independent_variables',
      source: 'a := 2;\nb := 3;\na * b;\n',
      expected: '6'),
  // --- Unevaluated symbolic expressions: a free symbol alone, and
  // every arithmetic head with a symbolic operand (Add/Sub/Mul/Div/Neg
  // via `inert_apply`). ---
  _Case(name: 'free_symbol_alone', source: 'x;\n', expected: 'x'),
  _Case(name: 'free_symbol_addition', source: 'x + y;\n', expected: 'x + y'),
  _Case(
      name: 'mixed_concrete_and_symbolic_multiplication',
      source: '2 * x;\n',
      expected: '2*x'),
  _Case(name: 'symbolic_subtraction', source: 'x - y;\n', expected: 'x - y'),
  _Case(
      name: 'symbolic_division_stays_unevaluated',
      source: 'x / y;\n',
      expected: 'x/y'),
  _Case(name: 'negation_of_a_free_symbol', source: '-x;\n', expected: '-x'),
  _Case(
      name: 'chained_symbolic_addition_nests_left_associatively',
      source: 'x + y + z;\n',
      expected: 'x + y + z'),
  _Case(
      name: 'assigned_value_used_inside_a_symbolic_expression',
      source: 'x := 2;\nx + y;\n',
      expected: '2 + y'),
];

/// Compiled path: `compileSource` → `reduce_vm::run` → [readBack] →
/// the same `print_reduce` function the native runtime uses.
String _compiled(String name, String source) {
  final module = compileSource(source, 'oracle');
  final value = run(module);
  return printReduce(readBack(value));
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
// Faithful port of `reduce-runtime`'s `print_reduce` (test
// scaffolding). Covers every `IRNode` shape.
// ---------------------------------------------------------------------------

/// Render an [sir.IRNode] as a Reduce surface string.
String printReduce(sir.IRNode node) => _printAt(node, _precLowest);

const _precLowest = 0;
const _precOr = 1;
const _precAnd = 2;
const _precNotCmp = 3;
const _precCons = 4;
const _precAdd = 5;
const _precMul = 6;
const _precNeg = 7;
const _precPow = 8;
const _precAtom = 9;

// Head names with no `sir` constant (test scaffolding only).
const consHead = 'Cons';
const compoundExpressionHead = 'CompoundExpression';
const firstHead = 'First';
const secondHead = 'Second';
const thirdHead = 'Third';
const restHead = 'Rest';
const partHead = 'Part';
const appendHead = 'Append';
const reverseHead = 'Reverse';

String _printAt(sir.IRNode node, int parentPrec) {
  final rendered = _render(node);
  final text = rendered.$1;
  final prec = rendered.$2;
  return prec < parentPrec ? '($text)' : text;
}

(String, int) _render(sir.IRNode node) {
  switch (node) {
    case sir.IntegerNode(:final value):
      return (value.toString(), _precAtom);
    case sir.FloatNode(:final value):
      // Dart's own rendering: it agrees with Rust's `{:?}` on the
      // pinned `1.5`, and the oracle corpus never produces a float
      // (v0 has no float representation at all).
      return ('$value', _precAtom);
    case sir.RationalNode(:final numer, :final denom):
      return ('$numer/$denom', _precMul);
    case sir.StrNode(:final value):
      return ('"$value"', _precAtom);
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
    final logic = _naryLogic(headName);
    if (logic != null) {
      if (args.length >= 2) {
        final parts = args.map((a) => _printAt(a, logic.$2)).join(logic.$1);
        return (parts, logic.$2);
      }
      if (args.length == 1) {
        return _render(args[0]);
      }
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
    if (headName == sir.not && args.length == 1) {
      final inner = _printAt(args[0], _precNotCmp);
      return ('not $inner', _precNotCmp);
    }
    if (headName == sir.list) {
      return (_renderList(args), _precAtom);
    }
    if (headName == sir.if_ && args.length == 2) {
      return (
        'if ${printReduce(args[0])} then ${printReduce(args[1])}',
        _precAtom
      );
    }
    if (headName == sir.if_ && args.length == 3) {
      return (
        'if ${printReduce(args[0])} then ${printReduce(args[1])} '
            'else ${printReduce(args[2])}',
        _precAtom
      );
    }
    if (headName == compoundExpressionHead && args.isNotEmpty) {
      final parts = args.map(printReduce).join('; ');
      return ('<< $parts >>', _precAtom);
    }
    final surface = _irHeadToSurface(headName) ?? headName;
    final parts = args.map(printReduce).join(', ');
    return ('$surface($parts)', _precAtom);
  }

  final headText = _printAt(app.head, _precAtom);
  final parts = args.map(printReduce).join(', ');
  return ('$headText($parts)', _precAtom);
}

/// Binary infix arithmetic/comparison/cons operators — (surface,
/// precedence).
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
      return (' = ', _precNotCmp);
    case sir.notEqual:
      return (' neq ', _precNotCmp);
    case sir.less:
      return (' < ', _precNotCmp);
    case sir.greater:
      return (' > ', _precNotCmp);
    case sir.lessEqual:
      return (' <= ', _precNotCmp);
    case sir.greaterEqual:
      return (' >= ', _precNotCmp);
    case consHead:
      return (' . ', _precCons);
    default:
      return null;
  }
}

/// n-ary logic operators — (join-text, precedence).
(String, int)? _naryLogic(String name) {
  switch (name) {
    case sir.and:
      return (' and ', _precAnd);
    case sir.or:
      return (' or ', _precOr);
    default:
      return null;
  }
}

/// Render a `List(...)` node back to Reduce's curly-brace syntax:
/// always flat, comma-separated.
String _renderList(List<sir.IRNode> args) {
  return '{${args.map(printReduce).join(', ')}}';
}

/// The IR→surface head dictionary: canonical IR heads back to
/// Reduce's lowercase surface spelling. Unrecognised heads render
/// as-typed.
String? _irHeadToSurface(String name) {
  switch (name) {
    case firstHead:
      return 'first';
    case secondHead:
      return 'second';
    case thirdHead:
      return 'third';
    case restHead:
      return 'rest';
    case partHead:
      return 'part';
    case appendHead:
      return 'append';
    case reverseHead:
      return 'reverse';
    default:
      return null;
  }
}

void main() {
  group('oracle', () {
    test('corpus matches native reduce runtime', () {
      final failures = <String>[];

      for (final c in _corpus) {
        final got = _compiled(c.name, c.source);
        if (got != c.expected) {
          failures.add(
              '${c.name}: reduce-iir-compiler -> reduce-vm disagrees with the reduce-runtime ground truth (got $got, expected ${c.expected})');
        }
      }

      expect(failures, isEmpty,
          reason: 'oracle corpus mismatches '
              '(${failures.length} of ${_corpus.length}):\n${failures.join('\n')}');
    });
  });
}
