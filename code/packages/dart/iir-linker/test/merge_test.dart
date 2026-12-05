/// Mirrors of the reference `merge` tests.
///
/// The reference's debug-only precondition-guard test
/// (`merge_guards_the_one_owner_precondition_in_debug_builds`,
/// `#[cfg(debug_assertions)] + #[should_panic]`) is intentionally
/// not mirrored: this port omits debug-only panics, and the
/// one-owner rule is enforced by `link` (covered by the
/// `ConflictingExport` tests).
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_linker/iir_linker.dart';
import 'package:test/test.dart';

iir.IIRFunction _makeFn(String name) => iir.IIRFunction(
      name: name,
      params: [],
      returnType: 'void',
      instructions: [
        iir.IIRInstr(op: 'ret_void', srcs: [], typeHint: 'void'),
      ],
    );

/// A function whose only work is `call(callee)`.
iir.IIRFunction _makeFnCalling(String name, String callee) => iir.IIRFunction(
      name: name,
      params: [],
      returnType: 'void',
      instructions: [
        iir.IIRInstr(
          op: 'call',
          dest: '_ret',
          srcs: [iir.OpVar(callee)],
          typeHint: 'void',
        ),
        iir.IIRInstr(op: 'ret_void', srcs: [], typeHint: 'void'),
      ],
    );

/// A module shaped like Twig's output for
/// `(define (mk n) (lambda (x) …))`.
iir.IIRModule _moduleWithLambda(String module, String maker) {
  final m = iir.IIRModule(name: module, language: 'twig');
  m.entryPoint = null;
  m.addOrReplace(iir.IIRFunction(
    name: '__lambda_0',
    params: [('n', 'any'), ('x', 'any')],
    returnType: 'any',
    instructions: [
      iir.IIRInstr(op: 'ret', srcs: [iir.OpVar('x')], typeHint: 'any'),
    ],
  ));
  m.addOrReplace(iir.IIRFunction(
    name: maker,
    params: [('n', 'any')],
    returnType: 'any',
    instructions: [
      iir.IIRInstr(
        op: 'alloc_closure',
        dest: 'c',
        srcs: [iir.OpStr('__lambda_0'), iir.OpVar('n')],
        typeHint: 'closure',
      ),
      iir.IIRInstr(op: 'ret', srcs: [iir.OpVar('c')], typeHint: 'any'),
    ],
  ));
  m.exports.add(iir.IIRExport(maker));
  return m;
}

iir.IIRModule _linkTwo(List<iir.IIRModule> modules) {
  final built = buildExportMap(modules);
  expect(built.errors, isEmpty,
      reason: 'unexpected export errors: ${built.errors}');
  return mergeModules(modules, built.map);
}

void main() {
  group('merge', () {
    test('merge single module preserves functions', () {
      final m = iir.IIRModule(name: 'app', language: 'twig');
      m.addOrReplace(_makeFn('main'));
      final modules = [m];
      final built = buildExportMap(modules);
      final merged = mergeModules(modules, built.map);
      expect(merged.functions, hasLength(1));
      expect(merged.getFunction('main'), isNotNull);
    });

    test('merge preserves entry point from first module', () {
      final m1 = iir.IIRModule(name: 'app', language: 'twig');
      m1.addOrReplace(_makeFn('main'));
      m1.entryPoint = 'main';

      final m2 = iir.IIRModule(name: 'lib', language: 'twig');
      m2.entryPoint = 'start';
      m2.addOrReplace(_makeFn('start'));

      final modules = [m1, m2];
      final built = buildExportMap(modules);
      final merged = mergeModules(modules, built.map);
      expect(merged.entryPoint, equals('main'));
    });

    test('merge renames private collision', () {
      // Both modules have a "helper" function — the second one gets
      // prefixed.
      final m1 = iir.IIRModule(name: 'a', language: 'twig');
      m1.entryPoint = null;
      m1.addOrReplace(_makeFn('helper'));

      final m2 = iir.IIRModule(name: 'b', language: 'twig');
      m2.entryPoint = null;
      m2.addOrReplace(_makeFn('helper'));

      final modules = [m1, m2];
      final built = buildExportMap(modules);
      final merged = mergeModules(modules, built.map);

      // One keeps "helper", the other gets "b::helper".
      final names = {
        for (final f in merged.functions) f.name,
      };
      expect(names.contains('helper'), isTrue);
      expect(names.contains('b::helper'), isTrue);
    });

    test('merge clears exports and imports', () {
      final m = iir.IIRModule(name: 'app', language: 'twig');
      m.addOrReplace(_makeFn('main'));
      m.exports.add(iir.IIRExport('main'));
      final modules = [m];
      final built = buildExportMap(modules);
      final merged = mergeModules(modules, built.map);
      expect(merged.exports, isEmpty);
      expect(merged.imports, isEmpty);
    });

    test('rewrite instr rewrites callee', () {
      final instr = iir.IIRInstr(
        op: 'call',
        dest: 'r',
        srcs: [iir.OpVar('old_name'), iir.OpVar('arg')],
        typeHint: 'void',
      );
      final rewritten = rewriteInstr(instr, {'old_name': 'new_name'});
      expect(rewritten.srcs[0], equals(iir.OpVar('new_name')));
      expect(rewritten.srcs[1], equals(iir.OpVar('arg')));
    });

    test('rewrite instr leaves non call unchanged', () {
      final instr = iir.IIRInstr(
        op: 'add',
        dest: 'r',
        srcs: [iir.OpVar('a'), iir.OpVar('b')],
        typeHint: 'i64',
      );
      final rewritten = rewriteInstr(instr, {'a': 'x'});
      // "add" is not a "call" — no rewrite.
      expect(rewritten.srcs[0], equals(iir.OpVar('a')));
    });

    test('alloc closure body name follows rename', () {
      // Both modules define `__lambda_0`. `adder` claims the bare
      // name; `subber`'s copy becomes `subber::__lambda_0`, and
      // subber's `alloc_closure` must be rewritten to point at it.
      final merged = _linkTwo([
        _moduleWithLambda('adder', 'make_adder'),
        _moduleWithLambda('subber', 'make_subber'),
      ]);
      expect(merged.getFunction('subber::__lambda_0'), isNotNull);

      iir.Operand closureTarget(String maker) {
        final f = merged.getFunction(maker)!;
        final alloc = f.instructions.firstWhere((i) => i.op == 'alloc_closure');
        return alloc.srcs[0];
      }

      expect(closureTarget('make_adder'), equals(iir.OpStr('__lambda_0')));
      expect(
          closureTarget('make_subber'), equals(iir.OpStr('subber::__lambda_0')),
          reason: "subber's closure must name subber's own lambda body");
      // The capture operand is untouched.
      final f = merged.getFunction('make_subber')!;
      expect(f.instructions[0].srcs[1], equals(iir.OpVar('n')));
    });

    test('private call follows rename within its module', () {
      // `b` calls its own private `helper`; `a` already claimed
      // `helper`. b's call must go to `b::helper`.
      final a = iir.IIRModule(name: 'a', language: 'twig');
      a.entryPoint = null;
      a.addOrReplace(_makeFn('helper'));

      final b = iir.IIRModule(name: 'b', language: 'twig');
      b.entryPoint = null;
      b.addOrReplace(_makeFn('helper'));
      b.addOrReplace(_makeFnCalling('run_b', 'helper'));

      final merged = _linkTwo([a, b]);
      final runB = merged.getFunction('run_b')!;
      expect(runB.instructions[0].srcs[0], equals(iir.OpVar('b::helper')));
    });

    test('string constants are not mistaken for function names', () {
      // A user string literal that happens to spell a renamed
      // function's name is data — it must survive unchanged.
      final a = iir.IIRModule(name: 'a', language: 'twig');
      a.entryPoint = null;
      a.addOrReplace(_makeFn('helper'));

      final b = iir.IIRModule(name: 'b', language: 'twig');
      b.entryPoint = null;
      b.addOrReplace(_makeFn('helper'));
      b.addOrReplace(iir.IIRFunction(
        name: 'greet',
        params: [],
        returnType: 'any',
        instructions: [
          iir.IIRInstr(
              op: 'const',
              dest: 's',
              srcs: [iir.OpStr('helper')],
              typeHint: 'str'),
          iir.IIRInstr(
            op: 'global_store',
            srcs: [iir.OpStr('helper'), iir.OpVar('s')],
            typeHint: 'void',
          ),
          iir.IIRInstr(op: 'ret', srcs: [iir.OpVar('s')], typeHint: 'any'),
        ],
      ));

      final merged = _linkTwo([a, b]);
      final greet = merged.getFunction('greet')!;
      expect(greet.instructions[0].srcs[0], equals(iir.OpStr('helper')));
      expect(greet.instructions[1].srcs[0], equals(iir.OpStr('helper')));
    });

    test('import still wins over same named private function', () {
      // `app` both imports `helper` from `lib` and defines a private
      // `helper`. The import wins.
      final lib = iir.IIRModule(name: 'lib', language: 'twig');
      lib.entryPoint = null;
      lib.addOrReplace(_makeFn('helper'));
      lib.exports.add(iir.IIRExport('helper'));

      final app = iir.IIRModule(name: 'app', language: 'twig');
      app.entryPoint = null;
      app.addOrReplace(_makeFn('helper'));
      app.addOrReplace(_makeFnCalling('run', 'helper'));
      app.imports.add(iir.IIRImport('lib', 'helper', 'any'));

      final merged = _linkTwo([lib, app]);
      expect(merged.getFunction('app::helper'), isNotNull);
      final run = merged.getFunction('run')!;
      expect(run.instructions[0].srcs[0], equals(iir.OpVar('helper')));
    });

    test('entry point follows rename', () {
      // `lib` comes first and has a function called `main` but no
      // entry point; `app` is the program and its `main` gets
      // renamed. The merged entry point must be app's renamed `main`.
      final lib = iir.IIRModule(name: 'lib', language: 'twig');
      lib.entryPoint = null;
      lib.addOrReplace(_makeFn('main'));

      final app = iir.IIRModule(name: 'app', language: 'twig');
      app.addOrReplace(_makeFn('main'));
      app.entryPoint = 'main';

      final merged = _linkTwo([lib, app]);
      expect(merged.entryPoint, equals('app::main'));
    });

    test('duplicate names in one module bind to the first', () {
      // Twig emits the user's `(define (main) …)` *and* its
      // synthesized top-level `main` into the same module. The
      // second copy is renamed apart, but references to `main` —
      // including the entry point — must keep meaning the first one.
      final app = iir.IIRModule(name: 'app', language: 'twig');
      app.entryPoint = 'main';
      final userMain = _makeFn('main');
      userMain.returnType = 'user'; // marker to tell them apart
      app.functions.add(userMain);
      app.functions.add(_makeFn('main')); // synthesized duplicate
      app.functions.add(_makeFnCalling('caller', 'main'));

      final merged = _linkTwo([app]);
      expect(merged.entryPoint, equals('main'));
      expect(merged.getFunction('main')!.returnType, equals('user'));
      final caller = merged.getFunction('caller')!;
      expect(caller.instructions[0].srcs[0], equals(iir.OpVar('main')));
    });

    test('first free suffix skips taken names and resumes', () {
      final taken = {'b::c\$0', 'b::c\$1', 'b::c\$3'};
      final next = <String, int>{};
      expect(firstFreeSuffix('b::c', taken, next), equals('b::c\$2'));
      // The caller inserts what it got; the next search resumes
      // after it instead of rescanning from $0.
      expect(firstFreeSuffix('b::c', taken, next), equals('b::c\$4'));
      // Each base keeps its own position.
      expect(firstFreeSuffix('x::y', taken, next), equals('x::y\$0'));
    });

    test('many same named functions in one module get distinct names', () {
      // `a` claims `f` and `b::f`; `b` holds five functions called
      // `f`. Every copy needs the `$N` fallback, and every name must
      // differ.
      final a = iir.IIRModule(name: 'a', language: 'twig');
      a.entryPoint = null;
      a.addOrReplace(_makeFn('f'));
      a.exports.add(iir.IIRExport('f'));
      a.exports.add(iir.IIRExport('f').withAlias('b::f'));
      final b = iir.IIRModule(name: 'b', language: 'twig');
      b.entryPoint = null;
      for (var i = 0; i < 5; i++) {
        b.functions.add(_makeFn('f'));
      }
      final merged = _linkTwo([a, b]);
      final names = {
        for (final f in merged.functions) f.name,
      };
      expect(names.length, equals(6), reason: 'got $names');
    });

    test('function name operand reads both spellings', () {
      final call =
          iir.IIRInstr(op: 'call', srcs: [iir.OpVar('f')], typeHint: 'any');
      final alloc = iir.IIRInstr(
          op: 'alloc_closure', srcs: [iir.OpStr('g')], typeHint: 'any');
      final bad =
          iir.IIRInstr(op: 'call', srcs: [iir.OpInt(1)], typeHint: 'any');
      final data =
          iir.IIRInstr(op: 'const', srcs: [iir.OpStr('h')], typeHint: 'str');
      expect(functionNameOperand(call), equals('f'));
      expect(functionNameOperand(alloc), equals('g'));
      expect(functionNameOperand(bad), isNull);
      expect(functionNameOperand(data), isNull);
    });

    test('function name slot table', () {
      expect(functionNameSlot('call'), equals(0));
      expect(functionNameSlot('alloc_closure'), equals(0));
      expect(functionNameSlot('task_spawn'), equals(0));
      expect(functionNameSlot('group_spawn'), equals(1));
      for (final dataOp in [
        'const',
        'global_load',
        'global_store',
        'catch',
        'call_closure',
        'call_builtin'
      ]) {
        expect(functionNameSlot(dataOp), isNull,
            reason: '$dataOp has no function-name slot');
      }
    });

    test('rewrite instr preserves operand spelling and slot', () {
      final renames = {'f': 'm::f'};

      final alloc = iir.IIRInstr(
        op: 'alloc_closure',
        dest: 'c',
        srcs: [iir.OpStr('f'), iir.OpVar('f')],
        typeHint: 'closure',
      );
      final out = rewriteInstr(alloc, renames);
      expect(out.srcs[0], equals(iir.OpStr('m::f')));
      // A capture register that happens to be called `f` is not a name.
      expect(out.srcs[1], equals(iir.OpVar('f')));

      final spawn = iir.IIRInstr(
        op: 'group_spawn',
        dest: 't',
        srcs: [iir.OpVar('f'), iir.OpVar('f')],
        typeHint: 'any',
      );
      final out2 = rewriteInstr(spawn, renames);
      expect(out2.srcs[0], equals(iir.OpVar('f')),
          reason: 'slot 0 is the group');
      expect(out2.srcs[1], equals(iir.OpVar('m::f')));
    });
  });
}
