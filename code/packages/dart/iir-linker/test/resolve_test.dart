/// Mirrors of the reference `resolve` tests.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_linker/iir_linker.dart';
import 'package:test/test.dart';

iir.IIRFunction _makeFn(
        String name, List<(String, String)> params, String ret) =>
    iir.IIRFunction(
      name: name,
      params: params,
      returnType: ret,
      instructions: [
        iir.IIRInstr(op: 'ret_void', srcs: [], typeHint: 'void'),
      ],
    );

iir.IIRModule _makeMathModule() {
  final m = iir.IIRModule(name: 'math', language: 'twig');
  m.entryPoint = null;
  m.addOrReplace(_makeFn('add', [('a', 'i64'), ('b', 'i64')], 'i64'));
  m.exports.add(iir.IIRExport('add'));
  return m;
}

iir.IIRFunction _fnWith(String name, List<iir.IIRInstr> instrs) =>
    iir.IIRFunction(
        name: name, params: [], returnType: 'any', instructions: instrs);

iir.IIRInstr _call(String callee) => iir.IIRInstr(
    op: 'call', dest: 'r', srcs: [iir.OpVar(callee)], typeHint: 'any');

void main() {
  group('resolve', () {
    test('export map built correctly', () {
      final math = _makeMathModule();
      final modules = [math];
      final built = buildExportMap(modules);
      expect(built.errors, isEmpty);
      expect(built.map.containsKey(('math', 'add')), isTrue);
    });

    test('export map alias used as key', () {
      final m = iir.IIRModule(name: 'math', language: 'twig');
      m.entryPoint = null;
      m.addOrReplace(_makeFn('internal_sqrt', [('x', 'f64')], 'f64'));
      m.exports.add(iir.IIRExport('internal_sqrt').withAlias('sqrt'));
      final modules = [m];
      final built = buildExportMap(modules);
      expect(built.errors, isEmpty);
      // Key is the *alias* ("sqrt"), not the internal name.
      expect(built.map.containsKey(('math', 'sqrt')), isTrue);
      expect(built.map.containsKey(('math', 'internal_sqrt')), isFalse);
    });

    test('duplicate export produces error', () {
      final m1 = iir.IIRModule(name: 'math', language: 'twig');
      m1.entryPoint = null;
      m1.addOrReplace(_makeFn('add', [], 'i64'));
      m1.exports.add(iir.IIRExport('add'));

      final m2 = iir.IIRModule(name: 'math', language: 'twig');
      m2.entryPoint = null;
      m2.addOrReplace(_makeFn('add', [], 'i64'));
      m2.exports.add(iir.IIRExport('add'));

      final modules = [m1, m2];
      final built = buildExportMap(modules);
      expect(built.errors, hasLength(1));
      final e = built.errors[0];
      expect(e, isA<DuplicateExport>());
      expect((e as DuplicateExport).functionName, equals('add'));
    });

    test('same public name from two modules is a conflict', () {
      final m1 = _makeMathModule();
      m1.name = 'left';
      final m2 = _makeMathModule();
      m2.name = 'right';
      final modules = [m1, m2];
      final built = buildExportMap(modules);
      expect(
          built.errors,
          equals([
            const ConflictingExport(
              functionName: 'add',
              firstModule: 'left',
              secondModule: 'right',
            )
          ]));
      // Both entries stay in the map so their importers still resolve.
      expect(built.map.containsKey(('left', 'add')), isTrue);
      expect(built.map.containsKey(('right', 'add')), isTrue);
    });

    test('same named modules report duplicate export not conflict', () {
      final modules = [_makeMathModule(), _makeMathModule()];
      final built = buildExportMap(modules);
      expect(built.errors, hasLength(1));
      expect(built.errors[0], isA<DuplicateExport>());
    });

    test('check module names accepts unique names', () {
      final other = _makeMathModule();
      other.name = 'other';
      expect(checkModuleNames([_makeMathModule(), other]), isEmpty);
    });

    test('check entry point with no entry is fine', () {
      expect(checkEntryPoint([_makeMathModule()]), isNull);
      expect(checkEntryPoint([]), isNull);
    });

    test('check entry point accepts defined function', () {
      final m = _makeMathModule();
      m.entryPoint = 'add';
      expect(checkEntryPoint([m]), isNull);
    });

    test('check entry point rejects missing function', () {
      final m = _makeMathModule();
      m.entryPoint = 'main';
      expect(
          checkEntryPoint([m]),
          equals(const UnresolvedEntryPoint(
            moduleName: 'math',
            entryPoint: 'main',
          )));
    });

    test('references to own functions and imports are accepted', () {
      final m = iir.IIRModule(name: 'app', language: 'twig');
      m.addOrReplace(_fnWith('own', []));
      m.addOrReplace(
          _fnWith('main', [_call('own'), _call('add'), _call('plus')]));
      m.imports.add(iir.IIRImport('math', 'add', 'any'));
      m.imports.add(iir.IIRImport('math', 'add', 'any').withLocalAlias('plus'));
      expect(checkFunctionReferences([m]), isEmpty);
    });

    test('a reference to an unknown name is undeclared', () {
      final m = iir.IIRModule(name: 'app', language: 'twig');
      m.addOrReplace(_fnWith('main', [_call('ghost')]));
      expect(
          checkFunctionReferences([m]),
          equals([
            const UndeclaredCall(
              inModule: 'app',
              inFunction: 'main',
              callee: 'ghost',
            )
          ]));
    });

    test('imports of one module do not cover another', () {
      // `lib` imports `add`; `app` does not — so `app`'s call is
      // undeclared even though some module imports that name.
      final lib = iir.IIRModule(name: 'lib', language: 'twig');
      lib.entryPoint = null;
      lib.imports.add(iir.IIRImport('math', 'add', 'any'));
      final app = iir.IIRModule(name: 'app', language: 'twig');
      app.addOrReplace(_fnWith('main', [_call('add')]));
      final errs = checkFunctionReferences([lib, app]);
      expect(errs, hasLength(1));
      final e = errs[0];
      expect(e, isA<UndeclaredCall>());
      expect((e as UndeclaredCall).inModule, equals('app'));
    });

    test('data operands and builtins are not function references', () {
      // `call_builtin`, string constants and global names live in
      // other namespaces; only function-name slots are checked. A
      // malformed slot (an integer callee) names no function.
      final m = iir.IIRModule(name: 'app', language: 'twig');
      m.addOrReplace(_fnWith('main', [
        iir.IIRInstr(
            op: 'call_builtin',
            dest: 'a',
            srcs: [iir.OpVar('host/read_file')],
            typeHint: 'any'),
        iir.IIRInstr(
            op: 'const',
            dest: 's',
            srcs: [iir.OpStr('ghost')],
            typeHint: 'str'),
        iir.IIRInstr(
            op: 'global_load',
            dest: 'g',
            srcs: [iir.OpStr('ghost')],
            typeHint: 'any'),
        iir.IIRInstr(
            op: 'call', dest: 'x', srcs: [iir.OpInt(7)], typeHint: 'any'),
        iir.IIRInstr(op: 'call', dest: 'y', srcs: [], typeHint: 'any'),
      ]));
      expect(checkFunctionReferences([m]), isEmpty);
    });

    test('resolve import satisfied', () {
      final math = _makeMathModule();
      final main = iir.IIRModule(name: 'main', language: 'twig');
      main.entryPoint = null;
      main.imports.add(iir.IIRImport('math', 'add', 'any'));
      final modules = [math, main];
      final built = buildExportMap(modules);
      final errs = resolveImports(modules, built.map);
      expect(errs, isEmpty);
    });

    test('resolve import unresolved', () {
      final main = iir.IIRModule(name: 'main', language: 'twig');
      main.entryPoint = null;
      main.imports.add(iir.IIRImport('math', 'missing_fn', 'any'));
      final modules = [main];
      final built = buildExportMap(modules);
      final errs = resolveImports(modules, built.map);
      expect(errs, hasLength(1));
      final e = errs[0];
      expect(e, isA<Unresolved>());
      expect((e as Unresolved).importFunction, equals('missing_fn'));
    });

    test('type check passes when matching', () {
      final math = _makeMathModule();
      final main = iir.IIRModule(name: 'main', language: 'twig');
      main.entryPoint = null;
      main.imports.add(
        iir.IIRImport('math', 'add', 'i64').withParams(['i64', 'i64']),
      );
      final modules = [math, main];
      final built = buildExportMap(modules);
      final errs = resolveImports(modules, built.map);
      expect(errs, isEmpty, reason: errs.join('\n'));
    });

    test('type check fails on param mismatch', () {
      final math = _makeMathModule(); // "add" takes (i64, i64) → i64
      final main = iir.IIRModule(name: 'main', language: 'twig');
      main.entryPoint = null;
      main.imports.add(
        iir.IIRImport('math', 'add', 'i64')
            .withParams(['f64', 'f64']), // wrong!
      );
      final modules = [math, main];
      final built = buildExportMap(modules);
      final errs = resolveImports(modules, built.map);
      expect(errs, hasLength(1));
      final e = errs[0];
      expect(e, isA<TypeMismatch>());
      expect((e as TypeMismatch).function, equals('add'));
    });

    test('type check skipped when import uses any', () {
      final math = _makeMathModule();
      final main = iir.IIRModule(name: 'main', language: 'twig');
      main.entryPoint = null;
      // "any" return type + empty params = skip type checking.
      main.imports.add(iir.IIRImport('math', 'add', 'any'));
      final modules = [math, main];
      final built = buildExportMap(modules);
      final errs = resolveImports(modules, built.map);
      expect(errs, isEmpty);
    });

    test('verify imports against works', () {
      final math = _makeMathModule();
      final main = iir.IIRModule(name: 'main', language: 'twig');
      main.entryPoint = null;
      main.imports.add(iir.IIRImport('math', 'add', 'any'));
      final errs = verifyImportsAgainst(main, [math]);
      expect(errs, isEmpty);
    });

    test('verify imports against returns unresolved', () {
      final math = _makeMathModule();
      final main = iir.IIRModule(name: 'main', language: 'twig');
      main.entryPoint = null;
      main.imports.add(iir.IIRImport('math', 'nonexistent', 'any'));
      final errs = verifyImportsAgainst(main, [math]);
      expect(errs, hasLength(1));
      final e = errs[0];
      expect(e, isA<Unresolved>());
      expect((e as Unresolved).importFunction, equals('nonexistent'));
    });
  });
}
