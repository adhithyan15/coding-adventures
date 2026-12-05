/// Mirrors of the reference `program_checker` tests (22 tests).
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;
import 'package:coding_adventures_lang_refinement_checker/lang_refinement_checker.dart';
import 'package:test/test.dart';

BigInt _i(int n) => BigInt.from(n);

rlt.Predicate _range(int lo, int hi) =>
    rlt.Range(lo: _i(lo), hi: _i(hi), inclusiveHi: false);

rlt.RefinedType _intAnnotation(rlt.Predicate pred) =>
    rlt.RefinedType.refined(const rlt.KindInt(), pred);

rlt.RefinedType _unrefined() => rlt.RefinedType.unrefined(const rlt.KindInt());

FunctionSignature _annotatedSig(String paramName) => FunctionSignature(
    params: [(paramName, _intAnnotation(_range(0, 128)))],
    returnType: _unrefined());

FunctionSignature _unannotatedSig(String paramName) => FunctionSignature(
    params: [(paramName, _unrefined())], returnType: _unrefined());

ProgramModule _makeModule(String name, List<(String, FunctionSignature)> fns) {
  final scope = ModuleScope();
  for (final (fnName, sig) in fns) {
    scope.register(fnName, sig);
  }
  return ProgramModule(name: name, scope: scope);
}

void main() {
  group('primary acceptance', () {
    test('strict mode rejects refinement incomplete module', () {
      // `decode` is fully annotated; `helper` has an unrefined param → violation.
      final scope = ModuleScope();
      scope.register(
          'decode',
          FunctionSignature(
              params: [('codepoint', _intAnnotation(_range(0, 128)))],
              returnType: _unrefined()));
      scope.register(
          'helper',
          FunctionSignature(
              params: [('x', _unrefined())], // ← `: any`
              returnType: _unrefined()));

      final modules = [ProgramModule(name: 'text/ascii', scope: scope)];
      final result = ProgramChecker().checkProgram(modules);

      expect(result.hasViolations(), isTrue,
          reason: 'incomplete module should have violations');
      expect(result.violationCount(), equals(1),
          reason: "only helper's param is unrefined");
      final v = result.violations[0];
      expect(v.moduleName, equals('text/ascii'));
      expect(v.functionName, equals('helper'));
      expect(v.kind, isA<UnrefinedParam>());
      expect((v.kind as UnrefinedParam).paramIndex, equals(0));
    });

    test('fully annotated program is clean', () {
      final modules = [
        _makeModule('text/ascii', [
          ('decode', _annotatedSig('codepoint')),
          ('encode', _annotatedSig('byte')),
        ])
      ];

      final result = ProgramChecker().checkProgram(modules);
      expect(result.isClean(), isTrue,
          reason: 'fully annotated program should be clean');
      expect(result.violationCount(), equals(0));
    });

    test('empty program is clean', () {
      final result = ProgramChecker().checkProgram([]);
      expect(result.isClean(), isTrue);
      expect(result.violationCount(), equals(0));
      expect(result.errorMessage().isEmpty, isTrue);
    });

    test('empty module is clean', () {
      final scope = ModuleScope();
      final modules = [ProgramModule(name: 'empty', scope: scope)];
      final result = ProgramChecker().checkProgram(modules);
      expect(result.isClean(), isTrue);
    });
  });

  group('unrefined parameters', () {
    test('unrefined first param is violation', () {
      final modules = [
        _makeModule('m', [('f', _unannotatedSig('x'))])
      ];
      final result = ProgramChecker().checkProgram(modules);

      expect(result.violationCount(), equals(1));
      final v = result.violations[0];
      expect(v.kind, isA<UnrefinedParam>());
      final kind = v.kind as UnrefinedParam;
      expect(kind.paramIndex, equals(0));
      expect(kind.paramName, equals('x'));
    });

    test('two unrefined params produce two violations', () {
      final sig = FunctionSignature(
          params: [('a', _unrefined()), ('b', _unrefined())],
          returnType: _unrefined());
      final modules = [
        _makeModule('m', [('f', sig)])
      ];
      final result = ProgramChecker().checkProgram(modules);

      expect(result.violationCount(), equals(2));
      expect(result.violations[0].kind, isA<UnrefinedParam>());
      expect(
          (result.violations[0].kind as UnrefinedParam).paramIndex, equals(0));
      expect(result.violations[1].kind, isA<UnrefinedParam>());
      expect(
          (result.violations[1].kind as UnrefinedParam).paramIndex, equals(1));
    });

    test('mixed params one violation', () {
      final sig = FunctionSignature(params: [
        ('lo', _intAnnotation(_range(0, 100))), // ✓
        ('hi', _unrefined()), // ✗
      ], returnType: _unrefined());
      final modules = [
        _makeModule('math', [('clamp', sig)])
      ];
      final result = ProgramChecker().checkProgram(modules);

      expect(result.violationCount(), equals(1));
      expect(result.violations[0].kind, isA<UnrefinedParam>());
      final kind = result.violations[0].kind as UnrefinedParam;
      expect(kind.paramIndex, equals(1));
      expect(kind.paramName, equals('hi'));
    });

    test('zero param function is clean', () {
      final sig = FunctionSignature(params: [], returnType: _unrefined());
      final modules = [
        _makeModule('m', [('noop', sig)])
      ];
      final result = ProgramChecker().checkProgram(modules);
      expect(result.isClean(), isTrue);
    });
  });

  group('return type checking', () {
    test('unrefined return not flagged by default', () {
      final modules = [
        _makeModule('m', [('f', _annotatedSig('x'))])
      ];
      // annotated_sig has unrefined return type.
      final result = ProgramChecker().checkProgram(modules);
      expect(result.isClean(), isTrue,
          reason: 'unrefined return not checked by default');
    });

    test('unrefined return flagged when enabled', () {
      final modules = [
        _makeModule('m', [('f', _annotatedSig('x'))])
      ];
      final result =
          ProgramChecker().withReturnTypeChecking().checkProgram(modules);
      expect(result.violationCount(), equals(1));
      expect(result.violations[0].kind, isA<UnrefinedReturn>());
      expect(result.violations[0].functionName, equals('f'));
    });

    test('annotated return passes return type check', () {
      final sig = FunctionSignature(
          params: [('x', _intAnnotation(_range(0, 128)))],
          returnType: _intAnnotation(_range(0, 128))); // annotated return ✓
      final modules = [
        _makeModule('m', [('f', sig)])
      ];
      final result =
          ProgramChecker().withReturnTypeChecking().checkProgram(modules);
      expect(result.isClean(), isTrue, reason: 'annotated return should pass');
    });

    test('unrefined param and return two violations', () {
      final modules = [
        _makeModule('m', [('f', _unannotatedSig('x'))])
      ];
      final result =
          ProgramChecker().withReturnTypeChecking().checkProgram(modules);
      // One for the param, one for the return.
      expect(result.violationCount(), equals(2));
      expect(result.violations.any((v) => v.kind is UnrefinedParam), isTrue);
      expect(result.violations.any((v) => v.kind is UnrefinedReturn), isTrue);
    });
  });

  group('multiple modules', () {
    test('violations across multiple modules collected', () {
      final modules = [
        _makeModule('auth', [('login', _unannotatedSig('token'))]),
        _makeModule('storage', [('read', _unannotatedSig('key'))]),
      ];
      final result = ProgramChecker().checkProgram(modules);

      expect(result.violationCount(), equals(2));
      // Each module contributes one violation.
      final moduleNames = result.violations.map((v) => v.moduleName).toList();
      expect(moduleNames.contains('auth'), isTrue);
      expect(moduleNames.contains('storage'), isTrue);
    });

    test('clean and dirty module mixed', () {
      final modules = [
        _makeModule('clean', [('f', _annotatedSig('x'))]),
        _makeModule('dirty', [('g', _unannotatedSig('y'))]),
      ];
      final result = ProgramChecker().checkProgram(modules);

      expect(result.violationCount(), equals(1));
      expect(result.violations[0].moduleName, equals('dirty'));
      expect(result.violations[0].functionName, equals('g'));
    });
  });

  group('result methods', () {
    test('error message empty when clean', () {
      final result = ProgramCheckResult(violations: []);
      expect(result.errorMessage().isEmpty, isTrue);
    });

    test('error message lists violations', () {
      final modules = [
        _makeModule('m', [('f', _unannotatedSig('x'))])
      ];
      final result = ProgramChecker().checkProgram(modules);

      final msg = result.errorMessage();
      expect(msg.contains('1 refinement annotation violation'), isTrue,
          reason: 'count in message: $msg');
      expect(msg.contains("parameter 0 'x'"), isTrue,
          reason: 'param info in message: $msg');
      expect(msg.contains('[m]'), isTrue,
          reason: 'module name in message: $msg');
    });

    test('violating modules returns correct names', () {
      final modules = [
        _makeModule('clean', [('f', _annotatedSig('x'))]),
        _makeModule('dirty', [('g', _unannotatedSig('y'))]),
      ];
      final result = ProgramChecker().checkProgram(modules);
      final violators = result.violatingModules();
      expect(violators, equals(['dirty']));
    });

    test('violating modules deduplicates', () {
      // Two violations in the same module.
      final sig = FunctionSignature(
          params: [('a', _unrefined()), ('b', _unrefined())],
          returnType: _unrefined());
      final modules = [
        _makeModule('m', [('f', sig)])
      ];
      final result = ProgramChecker().checkProgram(modules);

      expect(result.violationCount(), equals(2),
          reason: 'two param violations');
      final violators = result.violatingModules();
      expect(violators.length, equals(1),
          reason: 'deduplicated to one module name');
      expect(violators[0], equals('m'));
    });

    test('violation count matches vec len', () {
      final modules = [
        _makeModule('m', [
          ('f', _unannotatedSig('x')),
          ('g', _unannotatedSig('y')),
        ])
      ];
      final result = ProgramChecker().checkProgram(modules);
      expect(result.violationCount(), equals(result.violations.length));
    });
  });

  group('description format', () {
    test('violation description format param', () {
      final modules = [
        _makeModule('text/ascii', [('decode', _unannotatedSig('codepoint'))])
      ];
      final result = ProgramChecker().checkProgram(modules);

      final desc = result.violations[0].description;
      expect(desc.contains('[text/ascii]'), isTrue,
          reason: 'module in desc: $desc');
      expect(desc.contains('decode'), isTrue, reason: 'fn name in desc: $desc');
      expect(desc.contains('parameter 0'), isTrue,
          reason: 'param index in desc: $desc');
      expect(desc.contains("'codepoint'"), isTrue,
          reason: 'param name in desc: $desc');
      expect(desc.contains("': any'"), isTrue,
          reason: 'annotation label in desc: $desc');
    });

    test('violation description format return', () {
      final modules = [
        _makeModule('m', [('f', _annotatedSig('x'))])
      ];
      final result =
          ProgramChecker().withReturnTypeChecking().checkProgram(modules);

      final desc = result.violations[0].description;
      expect(desc.contains('return type'), isTrue,
          reason: 'return type in desc: $desc');
    });
  });

  group('checker default', () {
    test('program checker default same as new', () {
      final modules = [
        _makeModule('m', [('f', _annotatedSig('x'))])
      ];
      final r1 = ProgramChecker().checkProgram(modules);
      final r2 = ProgramChecker().checkProgram(modules);
      expect(r1.violationCount(), equals(r2.violationCount()));
    });
  });
}
