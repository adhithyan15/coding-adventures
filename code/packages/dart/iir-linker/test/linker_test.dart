/// Mirrors of the reference `linker` tests.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_linker/iir_linker.dart';
import 'package:test/test.dart';

iir.IIRFunction _makeRetVoidFn(String name, List<(String, String)> params) =>
    iir.IIRFunction(
      name: name,
      params: params,
      returnType: 'void',
      instructions: [
        iir.IIRInstr(op: 'ret_void', srcs: [], typeHint: 'void'),
      ],
    );

void main() {
  group('linker', () {
    test('link two modules produces merged', () {
      final math = iir.IIRModule(name: 'math', language: 'twig');
      math.entryPoint = null;
      math.addOrReplace(_makeRetVoidFn('add', [('a', 'i64'), ('b', 'i64')]));
      math.exports.add(iir.IIRExport('add'));

      final app = iir.IIRModule(name: 'app', language: 'twig');
      app.addOrReplace(_makeRetVoidFn('main', []));
      app.imports.add(iir.IIRImport('math', 'add', 'any'));

      final merged = link([math, app]);
      expect(merged.getFunction('add'), isNotNull);
      expect(merged.getFunction('main'), isNotNull);
    });

    test('link returns unresolved when import missing', () {
      final app = iir.IIRModule(name: 'app', language: 'twig');
      app.entryPoint = null;
      app.imports.add(iir.IIRImport('nonexistent', 'fn', 'any'));

      try {
        link([app]);
        fail('expected LinkErrors');
      } on LinkErrors catch (e) {
        expect(e.errors.any((x) => x is Unresolved), isTrue);
      }
    });

    test('link strict returns first error', () {
      final app = iir.IIRModule(name: 'app', language: 'twig');
      app.entryPoint = null;
      app.imports.add(iir.IIRImport('x', 'a', 'any'));
      app.imports.add(iir.IIRImport('x', 'b', 'any'));

      try {
        linkStrict([app]);
        fail('expected LinkError');
      } on LinkError catch (e) {
        expect(e, isA<Unresolved>());
      }
    });

    test('link single module no imports', () {
      final m = iir.IIRModule(name: 'prog', language: 'twig');
      m.addOrReplace(_makeRetVoidFn('main', []));
      final merged = link([m]);
      expect(merged.functions, hasLength(1));
      expect(merged.getFunction('main'), isNotNull);
    });

    test('link preserves entry point', () {
      final m = iir.IIRModule(name: 'app', language: 'twig');
      m.addOrReplace(_makeRetVoidFn('main', []));
      m.entryPoint = 'main';
      final merged = link([m]);
      expect(merged.entryPoint, equals('main'));
    });

    test('verify imports returns empty when satisfied', () {
      final math = iir.IIRModule(name: 'math', language: 'twig');
      math.entryPoint = null;
      math.addOrReplace(_makeRetVoidFn('add', []));
      math.exports.add(iir.IIRExport('add'));

      final app = iir.IIRModule(name: 'app', language: 'twig');
      app.entryPoint = null;
      app.imports.add(iir.IIRImport('math', 'add', 'any'));

      final errs = verifyImports(app, [math]);
      expect(errs, isEmpty);
    });

    test('verify imports returns error when not satisfied', () {
      final app = iir.IIRModule(name: 'app', language: 'twig');
      app.entryPoint = null;
      app.imports.add(iir.IIRImport('math', 'missing', 'any'));

      final errs = verifyImports(app, []);
      expect(errs, hasLength(1));
    });

    test('linker default is same as new', () {
      // The reference checks the Default impl; the Dart port checks
      // the const constructor links the same way.
      const l = IIRLinker();
      final m = iir.IIRModule(name: 't', language: 'x');
      m.entryPoint = null;
      final merged = l.link([m]);
      expect(merged.functions, isEmpty);
    });
  });
}
