/// Edge tests: the re-export is exact — identical entry points,
/// identical errors (messages and positions), and identical
/// behavior on representative accepted programs.
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_macsyma_iir_compiler/macsyma_iir_compiler.dart'
    as macsyma;
import 'package:coding_adventures_macsyma_vm/macsyma_vm.dart';
import 'package:coding_adventures_maxima_iir_compiler/maxima_iir_compiler.dart';
import 'package:test/test.dart';

void main() {
  group('re-export edges', () {
    test('entry points are the identical functions', () {
      expect(compileSource, equals(macsyma.compileSource));
      expect(compile, equals(macsyma.compile));
    });

    test('error type is identical', () {
      const e = MacsymaIirError(message: 'm', line: 1, column: 2);
      expect(e, isA<macsyma.MacsymaIirError>());
      expect(
          e,
          equals(
              const macsyma.MacsymaIirError(message: 'm', line: 1, column: 2)));
    });

    test('rejections carry identical messages and positions', () {
      for (final source in [
        '7 / 2\$\n',
        'x: 6\$ x / 2\$\n',
        'f(x) := x + 1\$\n',
        '(((\n',
      ]) {
        MacsymaIirError? a;
        macsyma.MacsymaIirError? b;
        try {
          compileSource(source, 't');
        } on MacsymaIirError catch (e) {
          a = e;
        }
        try {
          macsyma.compileSource(source, 't');
        } on macsyma.MacsymaIirError catch (e) {
          b = e;
        }
        expect(a, isNotNull, reason: source);
        expect(b, isNotNull, reason: source);
        expect(a!.message, equals(b!.message), reason: source);
        expect(a.line, equals(b.line), reason: source);
        expect(a.column, equals(b.column), reason: source);
      }
    });

    test('worksheet threading matches through the re-export', () {
      expect(evalInt('x: 3\$ x: x + 1\$ x\$'), equals(4));
      expect(evalInt('a: 2\$ b: 3\$ a * b\$'), equals(6));
    });

    test('symbolic heads match through the re-export', () {
      final module = compileSource('x + y\$', 't');
      final head = builtins.car([run(module)]);
      expect(nameOf(head.asSymbol()!), equals('Add'));
    });

    test('module shape matches', () {
      final module = compileSource('42\$\n', 't');
      expect(module.language, equals('macsyma'));
      expect(module.entryPoint, equals('main'));
      expect(module.functions.single.name, equals('main'));
    });
  });
}

int evalInt(String source) => run(compileSource(source, 't')).asInt()!;
