/// Edge tests: branches and corners the reference mirrors do not reach.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
import 'package:test/test.dart';

iir.IIRModule _makeModule(List<iir.IIRInstr> instrs, {String name = 'main'}) =>
    iir.IIRModule(name: 'test', language: 'tetrad')
      ..functions.add(
        iir.IIRFunction(
          name: name,
          params: [],
          returnType: 'void',
          instructions: instrs,
        ),
      );

iir.IIRInstr _instr(
  String op, {
  String? dest,
  List<iir.Operand> srcs = const [],
  required String typeHint,
}) =>
    iir.IIRInstr(op: op, dest: dest, srcs: srcs, typeHint: typeHint);

TypeCheckReport _report(double fraction, TypingTier tier) => TypeCheckReport(
      tier: tier,
      typedFraction: fraction,
      errors: [],
      warnings: [],
      inferredTypes: {},
    );

void main() {
  group('tier edges', () {
    test('partial display rounds ties to even', () {
      expect(const Partial(0.125).toString(), equals('Partial(12%)'));
      expect(const Partial(0.135).toString(), equals('Partial(14%)'));
    });

    test('partial display rounds off-tie fractions', () {
      expect(const Partial(0.126).toString(), equals('Partial(13%)'));
      expect(const Partial(0.124).toString(), equals('Partial(12%)'));
    });

    test('fromFraction NaN yields Partial NaN like the reference', () {
      // Caught by the typing-spectrum differential: float ops never
      // throw in Rust, but `.floor()` does on NaN in Dart.
      final t = TypingTier.fromFraction(double.nan);
      expect(t, isA<Partial>());
      expect((t as Partial).fraction.isNaN, isTrue);
    });

    test('partial display formats specials, huge, and negatives', () {
      expect(Partial(double.nan).toString(), equals('Partial(NaN%)'));
      expect(Partial(double.infinity).toString(), equals('Partial(inf%)'));
      expect(
        Partial(double.negativeInfinity).toString(),
        equals('Partial(-inf%)'),
      );
      expect(Partial(1e16).toString(), equals('Partial(1000000000000000000%)'));
      expect(const Partial(-0.125).toString(), equals('Partial(-12%)'));
    });

    test('tier equality and hash codes', () {
      expect(const Untyped() == const Untyped(), isTrue);
      expect(const FullyTyped() == const FullyTyped(), isTrue);
      expect(const Partial(0.5) == const Partial(0.5), isTrue);
      expect(const Partial(0.5) == const Partial(0.6), isFalse);
      expect(const Untyped() == const FullyTyped(), isFalse);
      expect(const Untyped() == const Partial(0.0), isFalse);
      expect('x' == const Untyped(), isFalse);
      expect(const Untyped().hashCode, equals(const Untyped().hashCode));
      expect(const Partial(0.5).hashCode, equals(const Partial(0.5).hashCode));
      expect(const FullyTyped().hashCode, equals(const FullyTyped().hashCode));
    });
  });

  group('error kind edges', () {
    test('full severity ordering', () {
      expect(
        ErrorKind.InvalidType.compareTo(ErrorKind.TypeMismatch),
        lessThan(0),
      );
      expect(
        ErrorKind.TypeMismatch.compareTo(ErrorKind.ConditionNotBool),
        lessThan(0),
      );
      expect(
        ErrorKind.ConditionNotBool.compareTo(ErrorKind.InvalidType),
        greaterThan(0),
      );
      expect(ErrorKind.InvalidType.compareTo(ErrorKind.InvalidType), equals(0));
      expect(ErrorKind.InvalidType <= ErrorKind.InvalidType, isTrue);
      expect(ErrorKind.InvalidType <= ErrorKind.TypeMismatch, isTrue);
      expect(ErrorKind.TypeMismatch <= ErrorKind.InvalidType, isFalse);
      expect(ErrorKind.ConditionNotBool > ErrorKind.TypeMismatch, isTrue);
      expect(ErrorKind.TypeMismatch > ErrorKind.ConditionNotBool, isFalse);
      expect(ErrorKind.ConditionNotBool >= ErrorKind.ConditionNotBool, isTrue);
      expect(ErrorKind.InvalidType >= ErrorKind.TypeMismatch, isFalse);
    });
  });

  group('diagnostic edges', () {
    test('error display matches exactly', () {
      final e = TypeCheckError(
        fnName: 'main',
        instrIdx: 3,
        kind: ErrorKind.TypeMismatch,
        message: "add: 'u8' vs 'f64'",
      );
      expect(
        e.toString(),
        equals("[TypeMismatch] main:3 — add: 'u8' vs 'f64'"),
      );
    });

    test('warning display matches exactly', () {
      final w = TypeCheckWarning(
        fnName: 'loop_body',
        instrIdx: 7,
        message: 'unresolved',
      );
      expect(w.toString(), equals('[warn] loop_body:7 — unresolved'));
    });

    test('error equality and hash codes', () {
      TypeCheckError make([String m = 'x']) => TypeCheckError(
            fnName: 'f',
            instrIdx: 1,
            kind: ErrorKind.InvalidType,
            message: m,
          );
      expect(make() == make(), isTrue);
      expect(make() == make('y'), isFalse);
      expect(
        make() ==
            TypeCheckError(
              fnName: 'g',
              instrIdx: 1,
              kind: ErrorKind.InvalidType,
              message: 'x',
            ),
        isFalse,
      );
      expect(
        make() ==
            TypeCheckError(
              fnName: 'f',
              instrIdx: 2,
              kind: ErrorKind.InvalidType,
              message: 'x',
            ),
        isFalse,
      );
      expect(
        make() ==
            TypeCheckError(
              fnName: 'f',
              instrIdx: 1,
              kind: ErrorKind.TypeMismatch,
              message: 'x',
            ),
        isFalse,
      );
      expect(make() == 'x', isFalse);
      expect(make().hashCode, equals(make().hashCode));
    });

    test('warning equality and hash codes', () {
      TypeCheckWarning make([String m = 'x']) =>
          TypeCheckWarning(fnName: 'f', instrIdx: 1, message: m);
      expect(make() == make(), isTrue);
      expect(make() == make('y'), isFalse);
      expect(
        make() == TypeCheckWarning(fnName: 'g', instrIdx: 1, message: 'x'),
        isFalse,
      );
      expect(
        make() == TypeCheckWarning(fnName: 'f', instrIdx: 2, message: 'x'),
        isFalse,
      );
      expect(make() == 'x', isFalse);
      expect(make().hashCode, equals(make().hashCode));
    });
  });

  group('report edges', () {
    test('toString delegates to summary', () {
      final r = _report(0.5, const Partial(0.5));
      expect(r.toString(), equals(r.summary()));
    });

    test('summary formats ties to even', () {
      expect(
        _report(0.125, const Partial(0.13)).summary(),
        contains('typed=12%'),
      );
      expect(
        _report(0.135, const Partial(0.14)).summary(),
        contains('typed=14%'),
      );
    });

    test('summary formats specials', () {
      expect(
        _report(double.nan, const Untyped()).summary(),
        contains('typed=NaN%'),
      );
      expect(
        _report(double.infinity, const FullyTyped()).summary(),
        contains('typed=inf%'),
      );
      expect(
        _report(double.negativeInfinity, const Untyped()).summary(),
        contains('typed=-inf%'),
      );
    });

    test('summary formats huge and negative fractions', () {
      expect(
        _report(1e16, const FullyTyped()).summary(),
        contains('typed=1000000000000000000%'),
      );
      expect(
        _report(-0.125, const Untyped()).summary(),
        contains('typed=-12%'),
      );
      expect(
        _report(-0.126, const Untyped()).summary(),
        contains('typed=-13%'),
      );
      expect(
        _report(-0.124, const Untyped()).summary(),
        contains('typed=-12%'),
      );
    });

    test('summary counts all fields', () {
      final r = TypeCheckReport(
        tier: const FullyTyped(),
        typedFraction: 1.0,
        errors: [
          TypeCheckError(
            fnName: 'f',
            instrIdx: 0,
            kind: ErrorKind.InvalidType,
            message: 'bad',
          ),
        ],
        warnings: [TypeCheckWarning(fnName: 'f', instrIdx: 1, message: 'hmm')],
        inferredTypes: {'x': 'i64', 'y': 'bool'},
      );
      expect(
        r.summary(),
        equals('tier=FullyTyped typed=100% errors=1 warnings=1 inferred=2'),
      );
    });
  });

  group('check edges', () {
    test('dest-less data op is not counted', () {
      final module = _makeModule([
        _instr('add', srcs: [iir.OpInt(1), iir.OpInt(2)], typeHint: 'u8'),
      ]);
      final report = checkModule(module);
      expect(report.ok(), isTrue);
      expect(report.tier, equals(const Untyped()));
      expect(report.typedFraction, equals(0.0));
    });

    test('void hint with dest is valid but not recorded', () {
      // x's void hint is legal, but x stays unrecorded, so the add
      // reading x plus a u8 sees only one known type: no mismatch.
      final module = _makeModule([
        _instr('foo', dest: 'x', srcs: [iir.OpInt(1)], typeHint: 'void'),
        _instr('const', dest: 'y', srcs: [iir.OpInt(2)], typeHint: 'u8'),
        _instr(
          'add',
          dest: 'z',
          srcs: [iir.OpVar('x'), iir.OpVar('y')],
          typeHint: 'u8',
        ),
      ]);
      final report = checkModule(module);
      expect(report.ok(), isTrue, reason: report.errors.join('\n'));
    });

    test('branch on untyped var is silent', () {
      final module = _makeModule([
        _instr(
          'jmp_if_true',
          srcs: [iir.OpVar('x'), iir.OpVar('L')],
          typeHint: 'any',
        ),
      ]);
      expect(checkModule(module).ok(), isTrue);
    });

    test('branch with no sources is silent', () {
      final module = _makeModule([_instr('jmp_if_false', typeHint: 'any')]);
      expect(checkModule(module).ok(), isTrue);
    });

    test('binary op with one unknown side is silent either way', () {
      for (final srcs in [
        [iir.OpVar('a'), iir.OpVar('ghost')],
        [iir.OpVar('ghost'), iir.OpVar('a')],
      ]) {
        final module = _makeModule([
          _instr('const', dest: 'a', srcs: [iir.OpInt(1)], typeHint: 'u8'),
          _instr('add', dest: 'c', srcs: srcs, typeHint: 'u8'),
        ]);
        expect(checkModule(module).ok(), isTrue);
      }
    });

    test('binary op with one source is silent', () {
      final module = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(1)], typeHint: 'u8'),
        _instr('add', dest: 'c', srcs: [iir.OpVar('a')], typeHint: 'u8'),
      ]);
      expect(checkModule(module).ok(), isTrue);
    });

    test('binary op on immediates is silent', () {
      // Immediates carry no SSA type, so no mismatch is possible.
      final module = _makeModule([
        _instr(
          'add',
          dest: 'c',
          srcs: [iir.OpInt(1), iir.OpFloat(2.0)],
          typeHint: 'u8',
        ),
      ]);
      expect(checkModule(module).ok(), isTrue);
    });

    test('measureTier agrees with checkModule', () {
      final empty = iir.IIRModule(name: 'e', language: 'tetrad');
      expect(measureTier(empty), equals(0.0));
      final module = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(1)], typeHint: 'u8'),
        _instr('const', dest: 'b', srcs: [iir.OpInt(2)], typeHint: 'any'),
        _instr('const', dest: 'c', srcs: [iir.OpInt(3)], typeHint: 'bool'),
      ]);
      expect(measureTier(module), equals(checkModule(module).typedFraction));
      expect(measureTier(module), equals(2 / 3));
    });

    test('invalid labels and branches still count errors', () {
      // A control op with a bogus hint is still an InvalidType error,
      // even though it never counts toward the fraction.
      final module = _makeModule([
        _instr('jmp_if_true', srcs: [iir.OpVar('x')], typeHint: 'bogus'),
      ]);
      final report = checkModule(module);
      expect(report.ok(), isFalse);
      expect(report.errors[0].kind, equals(ErrorKind.InvalidType));
      expect(report.tier, equals(const Untyped()));
    });
  });

  group('infer edges', () {
    test('const of var, str, bytes stays any', () {
      final m = _makeModule([
        _instr('const', dest: 'v', srcs: [iir.OpVar('x')], typeHint: 'any'),
        _instr('const', dest: 's', srcs: [iir.OpStr('g')], typeHint: 'any'),
        _instr(
          'const',
          dest: 'b',
          srcs: [
            iir.OpBytes([1, 2]),
          ],
          typeHint: 'any',
        ),
      ]);
      final inf = inferTypesMut(m);
      expect(inf, isEmpty);
      for (final i in m.functions[0].instructions) {
        expect(i.typeHint, equals('any'));
      }
    });

    test('const with no sources stays any', () {
      final m = _makeModule([_instr('const', dest: 'v', typeHint: 'any')]);
      expect(inferTypesMut(m), isEmpty);
    });

    test('load_reg and store_reg copy var types', () {
      final m = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(1)], typeHint: 'u8'),
        _instr('load_reg', dest: 'b', srcs: [iir.OpVar('a')], typeHint: 'any'),
        _instr('store_reg', dest: 'c', srcs: [iir.OpVar('b')], typeHint: 'any'),
      ]);
      final inf = inferTypesMut(m);
      expect(inf['b'], equals('u8'));
      expect(inf['c'], equals('u8'));
    });

    test('register copy without a typed var stays any', () {
      final m = _makeModule([
        _instr(
          'load_reg',
          dest: 'a',
          srcs: [iir.OpVar('ghost')],
          typeHint: 'any',
        ),
        _instr('load_reg', dest: 'b', srcs: [iir.OpInt(1)], typeHint: 'any'),
        _instr('load_reg', dest: 'c', typeHint: 'any'),
      ]);
      expect(inferTypesMut(m), isEmpty);
    });

    test('arith with one unknown side stays any', () {
      for (final srcs in [
        [iir.OpVar('ghost'), iir.OpInt(1)],
        [iir.OpInt(1), iir.OpVar('ghost')],
      ]) {
        final m = _makeModule([
          _instr('add', dest: 'c', srcs: srcs, typeHint: 'any'),
        ]);
        inferTypesMut(m);
        expect(m.functions[0].instructions[0].typeHint, equals('any'));
      }
    });

    test('arith with one source stays any', () {
      final m = _makeModule([
        _instr('add', dest: 'c', srcs: [iir.OpInt(1)], typeHint: 'any'),
      ]);
      inferTypesMut(m);
      expect(m.functions[0].instructions[0].typeHint, equals('any'));
    });

    test('immediate operand types drive inference', () {
      // Float literal + f64 var → f64 (R5 via immediates).
      final m = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpFloat(1.0)], typeHint: 'f64'),
        _instr(
          'add',
          dest: 'c',
          srcs: [iir.OpFloat(2.0), iir.OpVar('a')],
          typeHint: 'any',
        ),
        // Bool literal drives unary passthrough (R7).
        _instr('neg', dest: 'd', srcs: [iir.OpBool(true)], typeHint: 'any'),
      ]);
      inferTypesMut(m);
      expect(m.functions[0].instructions[1].typeHint, equals('f64'));
      expect(m.functions[0].instructions[2].typeHint, equals('bool'));
    });

    test('str and bytes operands block inference', () {
      final m = _makeModule([
        _instr(
          'add',
          dest: 'c',
          srcs: [iir.OpStr('g'), iir.OpStr('h')],
          typeHint: 'any',
        ),
        _instr(
          'add',
          dest: 'd',
          srcs: [
            iir.OpBytes([1]),
            iir.OpBytes([2]),
          ],
          typeHint: 'any',
        ),
      ]);
      inferTypesMut(m);
      expect(m.functions[0].instructions[0].typeHint, equals('any'));
      expect(m.functions[0].instructions[1].typeHint, equals('any'));
    });

    test('neg without a typed source stays any', () {
      final m = _makeModule([
        _instr('neg', dest: 'a', srcs: [iir.OpVar('ghost')], typeHint: 'any'),
        _instr('not', dest: 'b', typeHint: 'any'),
      ]);
      expect(inferTypesMut(m), isEmpty);
    });

    test('bitwise same-type infers, mixed stays', () {
      final m = _makeModule([
        _instr('const', dest: 'a', srcs: [iir.OpInt(1)], typeHint: 'u8'),
        _instr('const', dest: 'b', srcs: [iir.OpInt(2)], typeHint: 'u8'),
        _instr('const', dest: 'c', srcs: [iir.OpFloat(1.0)], typeHint: 'f64'),
        _instr(
          'and',
          dest: 'd',
          srcs: [iir.OpVar('a'), iir.OpVar('b')],
          typeHint: 'any',
        ),
        _instr(
          'or',
          dest: 'e',
          srcs: [iir.OpVar('a'), iir.OpVar('c')],
          typeHint: 'any',
        ),
      ]);
      inferTypesMut(m);
      expect(m.functions[0].instructions[3].typeHint, equals('u8'));
      expect(m.functions[0].instructions[4].typeHint, equals('any'));
    });

    test('inferred map reflects the last write across functions', () {
      final m = iir.IIRModule(name: 'test', language: 'tetrad')
        ..functions.add(
          iir.IIRFunction(
            name: 'f',
            params: [],
            returnType: 'void',
            instructions: [
              _instr('const', dest: 'x', srcs: [iir.OpInt(1)], typeHint: 'any'),
            ],
          ),
        )
        ..functions.add(
          iir.IIRFunction(
            name: 'g',
            params: [],
            returnType: 'void',
            instructions: [
              _instr(
                'const',
                dest: 'x',
                srcs: [iir.OpBool(true)],
                typeHint: 'any',
              ),
            ],
          ),
        );
      final inf = inferTypesMut(m);
      expect(inf['x'], equals('bool'));
    });
  });
}
