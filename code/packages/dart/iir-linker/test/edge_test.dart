/// Edge tests: branches and corners the reference mirrors do not reach.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_linker/iir_linker.dart';
import 'package:test/test.dart';

iir.IIRFunction _fn(String name) => iir.IIRFunction(
      name: name,
      params: [],
      returnType: 'void',
      instructions: [
        iir.IIRInstr(op: 'ret_void', srcs: [], typeHint: 'void'),
      ],
    );

iir.IIRModule _mod(String name) {
  final m = iir.IIRModule(name: name, language: 'twig');
  m.entryPoint = null;
  return m;
}

void main() {
  group('error edges', () {
    test('display escapes all special characters', () {
      // Quotes, backslash, newline, CR, tab, control, DEL, plus a
      // single quote (which Rust {:?} leaves alone).
      const e = Unresolved(
        importingModule: 'a"b\\c\nd\re\tf\x01g\x7Fh\'i',
        importModule: 'm',
        importFunction: 'f',
      );
      expect(
          e.toString(),
          equals('LinkError::Unresolved: module '
              '"a\\"b\\\\c\\nd\\re\\tf\\u{1}g\\u{7f}h\'i" requires "m"::"f" '
              'but no matching export was found'));
    });

    test('error equality, hash codes, and displays', () {
      // Unresolved (unequal variants + cross-type).
      const u = Unresolved(
          importingModule: 'a', importModule: 'b', importFunction: 'c');
      expect(
          u ==
              const Unresolved(
                  importingModule: 'a', importModule: 'b', importFunction: 'c'),
          isTrue);
      expect(
          u ==
              const Unresolved(
                  importingModule: 'x', importModule: 'b', importFunction: 'c'),
          isFalse);
      expect(
          u ==
              const Unresolved(
                  importingModule: 'a', importModule: 'x', importFunction: 'c'),
          isFalse);
      expect(
          u ==
              const Unresolved(
                  importingModule: 'a', importModule: 'b', importFunction: 'x'),
          isFalse);
      expect(u == 'x', isFalse);
      expect(u.hashCode, equals(u.hashCode));

      // TypeMismatch (list equality arms).
      final t = TypeMismatch(
          importingModule: 'a',
          exportingModule: 'b',
          function: 'c',
          expected: ['i64'],
          actual: ['i32']);
      expect(
          t ==
              TypeMismatch(
                  importingModule: 'a',
                  exportingModule: 'b',
                  function: 'c',
                  expected: ['i64'],
                  actual: ['i32']),
          isTrue);
      expect(
          t ==
              TypeMismatch(
                  importingModule: 'x',
                  exportingModule: 'b',
                  function: 'c',
                  expected: ['i64'],
                  actual: ['i32']),
          isFalse);
      expect(
          t ==
              TypeMismatch(
                  importingModule: 'a',
                  exportingModule: 'x',
                  function: 'c',
                  expected: ['i64'],
                  actual: ['i32']),
          isFalse);
      expect(
          t ==
              TypeMismatch(
                  importingModule: 'a',
                  exportingModule: 'b',
                  function: 'x',
                  expected: ['i64'],
                  actual: ['i32']),
          isFalse);
      expect(
          t ==
              TypeMismatch(
                  importingModule: 'a',
                  exportingModule: 'b',
                  function: 'c',
                  expected: ['i64', 'i64'],
                  actual: ['i32']),
          isFalse);
      expect(
          t ==
              TypeMismatch(
                  importingModule: 'a',
                  exportingModule: 'b',
                  function: 'c',
                  expected: ['f64'],
                  actual: ['i32']),
          isFalse);
      expect(
          t ==
              TypeMismatch(
                  importingModule: 'a',
                  exportingModule: 'b',
                  function: 'c',
                  expected: ['i64'],
                  actual: ['i64']),
          isFalse);
      expect(t == u, isFalse);
      expect(
          t.hashCode,
          equals(TypeMismatch(
              importingModule: 'a',
              exportingModule: 'b',
              function: 'c',
              expected: ['i64'],
              actual: ['i32']).hashCode));

      // Remaining variants: one unequal + hashCode each.
      expect(
          const DuplicateExport(moduleName: 'a', functionName: 'b') ==
              const DuplicateExport(moduleName: 'a', functionName: 'b'),
          isTrue);
      expect(
          const DuplicateExport(moduleName: 'a', functionName: 'b') ==
              const DuplicateExport(moduleName: 'x', functionName: 'b'),
          isFalse);
      expect(
          const DuplicateExport(moduleName: 'a', functionName: 'b') ==
              const DuplicateExport(moduleName: 'a', functionName: 'x'),
          isFalse);
      expect(
          const DuplicateExport(moduleName: 'a', functionName: 'b').hashCode,
          equals(const DuplicateExport(moduleName: 'a', functionName: 'b')
              .hashCode));

      expect(
          const ConflictingExport(
                  functionName: 'f', firstModule: 'l', secondModule: 'r') ==
              const ConflictingExport(
                  functionName: 'f', firstModule: 'l', secondModule: 'r'),
          isTrue);
      expect(
          const ConflictingExport(
                  functionName: 'f', firstModule: 'l', secondModule: 'r') ==
              const ConflictingExport(
                  functionName: 'x', firstModule: 'l', secondModule: 'r'),
          isFalse);
      expect(
          const ConflictingExport(
                  functionName: 'f', firstModule: 'l', secondModule: 'r') ==
              const ConflictingExport(
                  functionName: 'f', firstModule: 'x', secondModule: 'r'),
          isFalse);
      expect(
          const ConflictingExport(
                  functionName: 'f', firstModule: 'l', secondModule: 'r') ==
              const ConflictingExport(
                  functionName: 'f', firstModule: 'l', secondModule: 'x'),
          isFalse);
      expect(
          const ConflictingExport(
                  functionName: 'f', firstModule: 'l', secondModule: 'r')
              .hashCode,
          equals(const ConflictingExport(
                  functionName: 'f', firstModule: 'l', secondModule: 'r')
              .hashCode));

      expect(const DuplicateModuleName('u') == const DuplicateModuleName('u'),
          isTrue);
      expect(const DuplicateModuleName('u') == const DuplicateModuleName('x'),
          isFalse);
      expect(const DuplicateModuleName('u').hashCode,
          equals(const DuplicateModuleName('u').hashCode));

      expect(
          const UnresolvedEntryPoint(moduleName: 'a', entryPoint: 'e') ==
              const UnresolvedEntryPoint(moduleName: 'a', entryPoint: 'e'),
          isTrue);
      expect(
          const UnresolvedEntryPoint(moduleName: 'a', entryPoint: 'e') ==
              const UnresolvedEntryPoint(moduleName: 'x', entryPoint: 'e'),
          isFalse);
      expect(
          const UnresolvedEntryPoint(moduleName: 'a', entryPoint: 'e') ==
              const UnresolvedEntryPoint(moduleName: 'a', entryPoint: 'x'),
          isFalse);
      expect(
          const UnresolvedEntryPoint(moduleName: 'a', entryPoint: 'e').hashCode,
          equals(const UnresolvedEntryPoint(moduleName: 'a', entryPoint: 'e')
              .hashCode));

      expect(
          const UndeclaredCall(inModule: 'a', inFunction: 'b', callee: 'c') ==
              const UndeclaredCall(inModule: 'a', inFunction: 'b', callee: 'c'),
          isTrue);
      expect(
          const UndeclaredCall(inModule: 'a', inFunction: 'b', callee: 'c') ==
              const UndeclaredCall(inModule: 'x', inFunction: 'b', callee: 'c'),
          isFalse);
      expect(
          const UndeclaredCall(inModule: 'a', inFunction: 'b', callee: 'c') ==
              const UndeclaredCall(inModule: 'a', inFunction: 'x', callee: 'c'),
          isFalse);
      expect(
          const UndeclaredCall(inModule: 'a', inFunction: 'b', callee: 'c') ==
              const UndeclaredCall(inModule: 'a', inFunction: 'b', callee: 'x'),
          isFalse);
      expect(
          const UndeclaredCall(inModule: 'a', inFunction: 'b', callee: 'c')
              .hashCode,
          equals(
              const UndeclaredCall(inModule: 'a', inFunction: 'b', callee: 'c')
                  .hashCode));
    });

    test('LinkErrors joins displays with newlines', () {
      const errs = LinkErrors([
        Unresolved(
            importingModule: 'a', importModule: 'b', importFunction: 'c'),
        DuplicateModuleName('u'),
      ]);
      final lines = errs.toString().split('\n');
      expect(lines, hasLength(2));
      expect(lines[0], contains('Unresolved'));
      expect(lines[1], contains('DuplicateModuleName'));
      expect(errs, isA<Exception>());
    });
  });

  group('resolve edges', () {
    test('export of missing function adds no map entry', () {
      final m = _mod('math');
      m.exports.add(iir.IIRExport('ghost'));
      final built = buildExportMap([m]);
      expect(built.errors, isEmpty);
      expect(built.map.containsKey(('math', 'ghost')), isFalse);
      // And an import of it is Unresolved, not a crash.
      final app = _mod('app');
      app.imports.add(iir.IIRImport('math', 'ghost', 'any'));
      final errs = resolveImports([m, app], built.map);
      expect(errs, hasLength(1));
      expect(errs[0], isA<Unresolved>());
    });

    test('three same-named modules report once', () {
      final a = _mod('util');
      final b = _mod('util');
      final c = _mod('util');
      final errs = checkModuleNames([a, b, c]);
      expect(errs, hasLength(1));
      expect(errs[0], isA<DuplicateModuleName>());
    });

    test('entry point via import local name resolves', () {
      final app = iir.IIRModule(name: 'app', language: 'twig');
      app.imports.add(iir.IIRImport('lib', 'run', 'any'));
      app.entryPoint = 'run';
      expect(checkEntryPoint([app]), isNull);
      // Aliased local names count too.
      final app2 = iir.IIRModule(name: 'app', language: 'twig');
      app2.imports
          .add(iir.IIRImport('lib', 'run', 'any').withLocalAlias('start'));
      app2.entryPoint = 'start';
      expect(checkEntryPoint([app2]), isNull);
    });

    test('repeated undeclared reference reported once per function', () {
      iir.IIRInstr call(String c) => iir.IIRInstr(
          op: 'call', dest: 'r', srcs: [iir.OpVar(c)], typeHint: 'any');
      final m = iir.IIRModule(name: 'app', language: 'twig');
      m.addOrReplace(iir.IIRFunction(
          name: 'a',
          params: [],
          returnType: 'void',
          instructions: [call('ghost'), call('ghost')]));
      m.addOrReplace(iir.IIRFunction(
          name: 'b',
          params: [],
          returnType: 'void',
          instructions: [call('ghost')]));
      final errs = checkFunctionReferences([m]);
      expect(errs, hasLength(2));
    });

    test('spawn and closure slots are checked too', () {
      final m = iir.IIRModule(name: 'app', language: 'twig');
      m.addOrReplace(iir.IIRFunction(
          name: 'main',
          params: [],
          returnType: 'void',
          instructions: [
            iir.IIRInstr(
                op: 'alloc_closure',
                dest: 'c',
                srcs: [iir.OpStr('ghost1')],
                typeHint: 'closure'),
            iir.IIRInstr(
                op: 'task_spawn',
                dest: 't',
                srcs: [iir.OpVar('ghost2')],
                typeHint: 'any'),
            iir.IIRInstr(
                op: 'group_spawn',
                dest: 'g',
                srcs: [iir.OpVar('grp'), iir.OpVar('ghost3')],
                typeHint: 'any'),
          ]));
      final errs = checkFunctionReferences([m]);
      expect(errs, hasLength(3));
    });

    test('return type mismatch reports singleton lists', () {
      final math = _mod('math');
      math.addOrReplace(iir.IIRFunction(
          name: 'add',
          params: [('a', 'i64'), ('b', 'i64')],
          returnType: 'i64',
          instructions: []));
      math.exports.add(iir.IIRExport('add'));
      final app = _mod('app');
      // Empty params + concrete return: only the return is checked.
      app.imports.add(iir.IIRImport('math', 'add', 'f64'));
      final built = buildExportMap([math, app]);
      final errs = resolveImports([math, app], built.map);
      expect(errs, hasLength(1));
      final e = errs[0] as TypeMismatch;
      expect(e.expected, equals(['f64']));
      expect(e.actual, equals(['i64']));
    });

    test('param and return mismatches report separately', () {
      final math = _mod('math');
      math.addOrReplace(iir.IIRFunction(
          name: 'add',
          params: [('a', 'i64')],
          returnType: 'i64',
          instructions: []));
      math.exports.add(iir.IIRExport('add'));
      final app = _mod('app');
      app.imports
          .add(iir.IIRImport('math', 'add', 'f64').withParams(['f64', 'f64']));
      final built = buildExportMap([math, app]);
      final errs = resolveImports([math, app], built.map);
      expect(errs, hasLength(2));
      expect(errs[0], isA<TypeMismatch>());
      expect(errs[1], isA<TypeMismatch>());
    });

    test('params with any return skips only the return check', () {
      final math = _mod('math');
      math.addOrReplace(iir.IIRFunction(
          name: 'add',
          params: [('a', 'i64')],
          returnType: 'weird',
          instructions: []));
      math.exports.add(iir.IIRExport('add'));
      final app = _mod('app');
      app.imports.add(iir.IIRImport('math', 'add', 'any').withParams(['i64']));
      final built = buildExportMap([math, app]);
      final errs = resolveImports([math, app], built.map);
      // Params match; the bogus return type is not checked ('any').
      expect(errs, isEmpty);
    });

    test('verify imports surfaces provider export errors', () {
      final math = _mod('math');
      math.addOrReplace(_fn('add'));
      math.exports.add(iir.IIRExport('add'));
      math.exports.add(iir.IIRExport('add')); // duplicate
      final app = _mod('app');
      app.imports.add(iir.IIRImport('math', 'add', 'any'));
      final errs = verifyImportsAgainst(app, [math]);
      expect(errs.any((e) => e is DuplicateExport), isTrue);
    });
  });

  group('merge edges', () {
    test('direct merge skips imports missing from the map', () {
      // mergeModules assumes link() ran first; called directly with
      // an unresolved import, it leaves the name bare instead of
      // crashing.
      final app = _mod('app');
      app.addOrReplace(iir.IIRFunction(
          name: 'main',
          params: [],
          returnType: 'void',
          instructions: [
            iir.IIRInstr(
                op: 'call',
                dest: 'r',
                srcs: [iir.OpVar('ghost')],
                typeHint: 'any'),
          ]));
      app.imports.add(iir.IIRImport('lib', 'ghost', 'any'));
      final built = buildExportMap([app]);
      final merged = mergeModules([app], built.map);
      final main = merged.getFunction('main')!;
      expect(main.instructions[0].srcs[0], equals(iir.OpVar('ghost')));
    });

    test('aliased import rewrites to the renamed target', () {
      // `plus` imports lib::add; the call to `plus` must become a
      // call to `add` even though no function is renamed here.
      final lib = _mod('lib');
      lib.addOrReplace(_fn('add'));
      lib.exports.add(iir.IIRExport('add'));
      final app = _mod('app');
      app.addOrReplace(iir.IIRFunction(
          name: 'main',
          params: [],
          returnType: 'void',
          instructions: [
            iir.IIRInstr(
                op: 'call',
                dest: 'r',
                srcs: [iir.OpVar('plus')],
                typeHint: 'any'),
          ]));
      app.imports
          .add(iir.IIRImport('lib', 'add', 'any').withLocalAlias('plus'));
      final merged = link([lib, app]);
      final main = merged.getFunction('main')!;
      expect(main.instructions[0].srcs[0], equals(iir.OpVar('add')));
    });

    test('rewrite misses leave the operand alone', () {
      iir.IIRInstr call(iir.Operand o) =>
          iir.IIRInstr(op: 'call', dest: 'r', srcs: [o], typeHint: 'any');
      const renames = {'y': 'z'};
      // Var not in the map.
      expect(rewriteInstr(call(iir.OpVar('x')), renames).srcs[0],
          equals(iir.OpVar('x')));
      // Str not in the map.
      final alloc = iir.IIRInstr(
          op: 'alloc_closure',
          dest: 'c',
          srcs: [iir.OpStr('x')],
          typeHint: 'closure');
      expect(rewriteInstr(alloc, renames).srcs[0], equals(iir.OpStr('x')));
      // Non-name operand at the slot.
      expect(rewriteInstr(call(iir.OpInt(1)), renames).srcs[0],
          equals(iir.OpInt(1)));
      // Missing slot operand.
      final short =
          iir.IIRInstr(op: 'group_spawn', dest: 'g', srcs: [], typeHint: 'any');
      expect(rewriteInstr(short, renames).srcs, isEmpty);
      // Empty renames: everything passes through untouched.
      expect(rewriteInstr(call(iir.OpVar('y')), {}).srcs[0],
          equals(iir.OpVar('y')));
    });

    test('function name operand with short srcs is null', () {
      final short =
          iir.IIRInstr(op: 'group_spawn', dest: 'g', srcs: [], typeHint: 'any');
      expect(functionNameOperand(short), isNull);
      final shortCall =
          iir.IIRInstr(op: 'call', dest: 'r', srcs: [], typeHint: 'any');
      expect(functionNameOperand(shortCall), isNull);
    });

    test('link of no modules yields the default shell', () {
      final merged = link([]);
      expect(merged.name, equals('merged'));
      expect(merged.language, equals('unknown'));
      expect(merged.functions, isEmpty);
      expect(merged.entryPoint, isNull);
      expect(merged.strMaxBytes, isNull);
    });

    test('merged ceiling is the tightest input', () {
      iir.IIRModule withCeiling(String name, int? ceiling) {
        final m = _mod(name);
        m.strMaxBytes = ceiling;
        return m;
      }

      expect(link([withCeiling('a', 64), withCeiling('b', 16)]).strMaxBytes,
          equals(16));
      expect(link([withCeiling('a', 16), withCeiling('b', 64)]).strMaxBytes,
          equals(16));
      expect(link([withCeiling('a', null), withCeiling('b', 32)]).strMaxBytes,
          equals(32));
      expect(link([withCeiling('a', null), withCeiling('b', null)]).strMaxBytes,
          isNull);
    });

    test('rewrite preserves function fields and resets counters', () {
      final lib = _mod('lib');
      lib.addOrReplace(_fn('helper'));
      final app = _mod('app');
      final helper = iir.IIRFunction(
        name: 'helper',
        params: [('x', 'i64')],
        returnType: 'i64',
        instructions: [
          iir.IIRInstr(op: 'ret', srcs: [iir.OpVar('x')], typeHint: 'i64'),
        ],
        registerCount: 4,
        callCount: 99,
        feedbackSlots: {1: 2},
        sourceMap: [iir.SourceLoc(3, 4)],
      );
      app.addOrReplace(helper);
      final merged = link([lib, app]);
      final renamed = merged.getFunction('app::helper')!;
      expect(renamed.params, equals([('x', 'i64')]));
      expect(renamed.returnType, equals('i64'));
      expect(renamed.registerCount, equals(4));
      expect(renamed.callCount, equals(0));
      expect(renamed.feedbackSlots, isEmpty);
      expect(renamed.sourceMap, equals([iir.SourceLoc(3, 4)]));
      expect(renamed.typeStatus, equals(helper.typeStatus));
    });
  });

  group('linker edges', () {
    test('link surfaces entry point errors', () {
      final app = iir.IIRModule(name: 'app', language: 'twig');
      app.addOrReplace(_fn('main'));
      app.entryPoint = 'ghost';
      try {
        link([app]);
        fail('expected LinkErrors');
      } on LinkErrors catch (e) {
        expect(e.errors.any((x) => x is UnresolvedEntryPoint), isTrue);
      }
    });

    test('link strict succeeds on clean input', () {
      final m = _mod('prog');
      m.addOrReplace(_fn('main'));
      final merged = linkStrict([m]);
      expect(merged.getFunction('main'), isNotNull);
    });
  });
}
