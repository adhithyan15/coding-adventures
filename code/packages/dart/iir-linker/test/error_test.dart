/// Mirrors of the reference `error` tests.
library;

import 'package:coding_adventures_iir_linker/iir_linker.dart';
import 'package:test/test.dart';

void main() {
  group('error', () {
    test('unresolved display contains function name', () {
      const e = Unresolved(
        importingModule: 'main',
        importModule: 'math',
        importFunction: 'sqrt',
      );
      final s = e.toString();
      expect(s, contains('sqrt'));
      expect(s, contains('math'));
      expect(s, contains('main'));
    });

    test('type mismatch display contains expected and actual', () {
      final e = TypeMismatch(
        importingModule: 'app',
        exportingModule: 'lib',
        function: 'add',
        expected: ['i64', 'i64'],
        actual: ['i32', 'i32'],
      );
      final s = e.toString();
      expect(s, contains('add'));
      expect(s, contains('i64'));
      expect(s, contains('i32'));
    });

    test('duplicate export display contains names', () {
      const e = DuplicateExport(
        moduleName: 'math',
        functionName: 'sqrt',
      );
      final s = e.toString();
      expect(s, contains('math'));
      expect(s, contains('sqrt'));
    });

    test('conflicting export display names both modules', () {
      const e = ConflictingExport(
        functionName: 'foo',
        firstModule: 'left',
        secondModule: 'right',
      );
      final s = e.toString();
      expect(s, contains('ConflictingExport'));
      expect(s, contains('foo'));
      expect(s, contains('left'));
      expect(s, contains('right'));
    });

    test('duplicate module name display contains name', () {
      const e = DuplicateModuleName('util');
      final s = e.toString();
      expect(s, contains('DuplicateModuleName'));
      expect(s, contains('util'));
    });

    test('unresolved entry point display contains module and name', () {
      const e = UnresolvedEntryPoint(
        moduleName: 'app',
        entryPoint: 'start',
      );
      final s = e.toString();
      expect(s, contains('UnresolvedEntryPoint'));
      expect(s, contains('app'));
      expect(s, contains('start'));
    });

    test('undeclared call display contains callee', () {
      const e = UndeclaredCall(
        inModule: 'app',
        inFunction: 'main',
        callee: 'mystery_fn',
      );
      final s = e.toString();
      expect(s, contains('mystery_fn'));
      expect(s, contains('main'));
    });

    test('link error implements Exception', () {
      // The reference checks the std::error::Error trait impl; the
      // Dart port checks the Exception interface instead.
      const LinkError e = Unresolved(
        importingModule: 'x',
        importModule: 'y',
        importFunction: 'z',
      );
      expect(e, isA<Exception>());
    });

    test('link error equality', () {
      // The reference checks clone() + PartialEq; Dart values are
      // compared directly (no clone needed).
      const e = Unresolved(
        importingModule: 'a',
        importModule: 'b',
        importFunction: 'c',
      );
      expect(
          e ==
              const Unresolved(
                importingModule: 'a',
                importModule: 'b',
                importFunction: 'c',
              ),
          isTrue);
    });
  });
}
