/// Mirrors of the reference `module_exports` tests (11 tests).
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:test/test.dart';

void main() {
  group('module exports', () {
    test('export public name no alias', () {
      final e = IIRExport('add');
      expect(e.functionName, equals('add'));
      expect(e.alias, isNull);
      expect(e.publicName(), equals('add'));
    });

    test('export public name with alias', () {
      final e = IIRExport('internal_sqrt').withAlias('sqrt');
      expect(e.functionName, equals('internal_sqrt'));
      expect(e.alias, equals('sqrt'));
      expect(e.publicName(), equals('sqrt'));
    });

    test('export clone is equal', () {
      final e = IIRExport('foo').withAlias('bar');
      expect(IIRExport('foo').withAlias('bar'), equals(e));
    });

    test('export debug format contains function name', () {
      final e = IIRExport('my_fn');
      expect(e.toString(), contains('my_fn'));
    });

    test('import local name no alias', () {
      final imp = IIRImport('math', 'add', 'i64');
      expect(imp.moduleName, equals('math'));
      expect(imp.functionName, equals('add'));
      expect(imp.localAlias, isNull);
      expect(imp.localName(), equals('add'));
      expect(imp.returnType, equals('i64'));
      expect(imp.paramTypes.isEmpty, isTrue);
    });

    test('import local name with alias', () {
      final imp = IIRImport('math', 'add', 'i64').withLocalAlias('math_add');
      expect(imp.localName(), equals('math_add'));
      expect(imp.functionName, equals('add'));
    });

    test('import with params', () {
      final imp = IIRImport('math', 'add', 'i64').withParams(['i64', 'i64']);
      expect(imp.paramTypes, equals(['i64', 'i64']));
    });

    test('import clone is equal', () {
      final imp = IIRImport('m', 'f', 'void').withLocalAlias('fa');
      expect(IIRImport('m', 'f', 'void').withLocalAlias('fa'), equals(imp));
    });

    test('import debug format contains module and function', () {
      final imp = IIRImport('mymod', 'myfunc', 'void');
      expect(imp.toString(), contains('mymod'));
      expect(imp.toString(), contains('myfunc'));
    });

    test('import any return type trusted', () {
      final imp = IIRImport('lib', 'compute', 'any');
      expect(imp.returnType, equals('any'));
      expect(imp.paramTypes.isEmpty, isTrue);
    });

    test('import void return type', () {
      final imp = IIRImport('io', 'print', 'void');
      expect(imp.returnType, equals('void'));
    });
  });
}
