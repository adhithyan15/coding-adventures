/// Fuzz campaign for `coding_adventures_dynval_runtime`, using
/// the in-lane `fuzz` package: hostile bytes drive values,
/// builtins, heap objects, interning, and display, and the model
/// asserts totality (only documented errors escape),
/// determinism, and agreement laws. Fixed seed, so the campaign
/// reproduces exactly.
library;

import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

/// Build a hostile but *valid* value: small ints, bools, nil,
/// interned symbols, and heap objects. Never fabricates slots
/// (those fail closed by design and are covered by edge tests).
LispyValue _value(Uint8List input, int k, int depth) {
  final b = _at(input, k);
  switch (b % 7) {
    case 0:
      return LispyValue.fromInt((b - 128) * 3);
    case 1:
      return b.isEven ? LispyValue.trueValue : LispyValue.falseValue;
    case 2:
      return LispyValue.nil;
    case 3:
      return LispyValue.symbol(intern('fz$b'));
    case 4:
      if (depth <= 0) {
        return LispyValue.fromInt(b);
      }
      return allocCons(
          _value(input, k + 1, depth - 1), _value(input, k + 3, depth - 1));
    case 5:
      return allocClosure(intern('fzfn'), [_value(input, k + 1, 0)]);
    default:
      return allocString([b, (b * 7) & 0xFF, 0xE9]);
  }
}

/// Structural key for a value: immediates by bits, heap objects
/// by shape (fresh allocations differ in address run to run, so
/// raw bits are not comparable across runs).
String _shapeKey(LispyValue v, [int depth = 0]) {
  if (depth > 60) {
    return '…';
  }
  if (!v.isHeap()) {
    return '${v.bits}';
  }
  if (isCons(v)) {
    return '(${_shapeKey(car(v)!, depth + 1)} . ${_shapeKey(cdr(v)!, depth + 1)})';
  }
  if (isClosure(v)) {
    final c = asClosure(v)!;
    return 'closure#${c.fnName.value}'
        '[${[
      for (final cap in c.captures) _shapeKey(cap, depth + 1)
    ].join(',')}]';
  }
  final bytes = stringBytes(v);
  if (bytes != null) {
    return 'str[${bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join()}]';
  }
  return '<heap?>';
}

/// Normalize volatile addresses out of error text.
String _normErr(String s) =>
    s.replaceAllMapped(RegExp('0x[0-9a-f]+'), (_) => '0xADDR');

/// Run a builtin by index over hostile args; returns a render or
/// the error display. Only documented errors may escape.
String _runBuiltin(int which, List<LispyValue> args) {
  final fns = <LispyValue Function(List<LispyValue>)>[
    builtins.add,
    builtins.sub,
    builtins.mul,
    builtins.div,
    builtins.eq,
    builtins.lt,
    builtins.gt,
    builtins.le,
    builtins.ge,
    builtins.quotient,
    builtins.remainder,
    builtins.modulo,
    builtins.cons,
    builtins.car,
    builtins.cdr,
    builtins.nullP,
    builtins.pairP,
    builtins.numberP,
    builtins.symbolP,
    builtins.booleanP,
    builtins.not,
    builtins.equalP,
    builtins.list,
    builtins.listP,
    builtins.length,
    builtins.append,
    builtins.reverse,
    builtins.listRef,
    builtins.assoc,
    builtins.symbolAppend,
    builtins.move_,
    builtins.dynNil,
    builtins.dynSymbol,
    builtins.makeClosure,
    builtins.makeBuiltinClosure,
    builtins.stringP,
    builtins.stringLength,
    builtins.stringRef,
    builtins.substring,
    builtins.stringAppend,
    builtins.makeString,
    builtins.stringEqP,
    builtins.stringLtP,
    builtins.stringGtP,
    builtins.numberToString,
    builtins.stringToNumber,
    builtins.stringToSymbol,
    builtins.symbolToString,
    builtins.charAlphabeticP,
    builtins.charNumericP,
    builtins.charWhitespaceP,
    builtins.charUpperCaseP,
    builtins.charLowerCaseP,
    builtins.charToInteger,
    builtins.integerToChar,
    builtins.charUpcase,
    builtins.charDowncase,
    builtins.print,
  ];
  try {
    return 'ok:${_shapeKey(fns[which % fns.length](args))}';
  } on RuntimeError catch (e) {
    return 'err:${_normErr('$e')}';
  } on StateError catch (e) {
    return 'slot:${_normErr('$e')}';
  }
}

String _render(LispyValue v) => '${v.bits}|$v';

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  try {
    if (input.length < 8) {
      return const OutcomePass();
    }
    cov.recordEdge(input[0] % 32);

    // Values: tag partition + display totality + determinism.
    final v = _value(input, 0, 3);
    cov.recordEdge(40 + v.tag());
    final d1 = _render(v);
    final d2 = _render(v);
    if (d1 != d2 || d1.isEmpty) {
      return const OutcomeCrash('model-divergence', ['display']);
    }
    final hits = [
      v.isInt(),
      v.isNil(),
      v.isTrue(),
      v.isFalse(),
      v.isSymbol(),
      v.isHeap()
    ].where((b) => b).length;
    if (hits != 1 && !(v.tag() == 4 || v.tag() == 6)) {
      return const OutcomeCrash('model-divergence', ['partition']);
    }

    // Builtin call: exactly one documented outcome, deterministic.
    final nargs = _at(input, 10) % 4;
    final args = [for (var i = 0; i < nargs; i++) _value(input, 20 + i * 5, 2)];
    final which = _at(input, 11);
    final r1 = _runBuiltin(which, args);
    final r2 = _runBuiltin(which, args);
    cov.recordEdge(50 + r1.length % 16);
    if (r1 != r2) {
      return const OutcomeCrash('model-divergence', ['determinism']);
    }

    // Heap round-trips through accessors.
    final cell = allocCons(_value(input, 40, 1), _value(input, 45, 1));
    if (!isCons(cell) || car(cell) == null || cdr(cell) == null) {
      return const OutcomeCrash('model-divergence', ['cons']);
    }
    final s = allocString([_at(input, 60), _at(input, 61)]);
    if (!isString(s) || stringBytes(s)!.length != 2) {
      return const OutcomeCrash('model-divergence', ['string']);
    }
    final clos = allocClosure(intern('fzc'), [_value(input, 62, 1)]);
    final got = asClosure(clos);
    if (got == null || got.captureCount != 1) {
      return const OutcomeCrash('model-divergence', ['closure']);
    }

    // Intern determinism.
    final id1 = intern('fzname${_at(input, 70)}');
    final id2 = intern('fzname${_at(input, 70)}');
    if (id1 != id2 || nameOf(id1) != 'fzname${_at(input, 70)}') {
      return const OutcomeCrash('model-divergence', ['intern']);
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
/// 645); longer ad-hoc runs import this file and pass bigger budgets.
FuzzReport runCampaign({int maxIterations = 2000, BigInt? seed}) => fuzzTarget(
      _corpus,
      FuzzOptions(
          maxIterations: maxIterations,
          maxInputLen: 96,
          seed: seed ?? BigInt.from(645)),
      _target,
    );

void main() {
  group('fuzz campaign', () {
    test('bounded run: total, deterministic, consistent', () {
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
