/// Property tests for `coding_adventures_iir_linker`, using the
/// in-lane `pbt` package: link determinism, merged-shape laws,
/// single-module near-identity, rewrite locality, and relink
/// stability — all with fixed seeds.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;
import 'package:coding_adventures_iir_linker/iir_linker.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

const _names = ['main', 'helper', 'add', 'run', 'f', 'g', 'start'];
const _modNames = ['app', 'lib', 'math', 'util'];
const _types = ['i64', 'u8', 'f64', 'bool', 'void', 'any'];
const _slotOps = ['call', 'alloc_closure', 'task_spawn', 'group_spawn'];

Gen<String> _name() => Gen.oneOf([for (final n in _names) Gen.constant(n)]);

Gen<String> _type() => Gen.oneOf([for (final t in _types) Gen.constant(t)]);

Gen<iir.Operand> _refOperand() => Gen.oneOf([
      _name().map(iir.OpVar.new),
      _name().map(iir.OpStr.new),
    ]);

Gen<iir.IIRInstr> _instr() => Gen.oneOf([
      // Function-name slot instructions.
      Gen.tuple2(Gen.oneOf([for (final o in _slotOps) Gen.constant(o)]),
              _refOperand())
          .map((t) =>
              iir.IIRInstr(op: t.$1, dest: 'r', srcs: [t.$2], typeHint: 'any')),
      // Data instructions.
      Gen.constant(iir.IIRInstr(
          op: 'const', dest: 'v', srcs: [iir.OpInt(1)], typeHint: 'i64')),
      Gen.constant(iir.IIRInstr(op: 'ret_void', srcs: [], typeHint: 'void')),
    ]);

Gen<iir.IIRFunction> _func() =>
    Gen.tuple2(_name(), Gen.list(0, 3, _instr())).map((t) => iir.IIRFunction(
        name: t.$1, params: [], returnType: 'void', instructions: t.$2));

Gen<iir.IIRExport> _export() => Gen.tuple2(_name(), Gen.boolean()).map((t) =>
    t.$2 ? iir.IIRExport(t.$1).withAlias('${t.$1}_pub') : iir.IIRExport(t.$1));

Gen<iir.IIRImport> _import() => Gen.tuple2(
        Gen.tuple2(_modName(), _name()), Gen.tuple2(_type(), Gen.boolean()))
    .map((t) => t.$2.$2
        ? iir.IIRImport(t.$1.$1, t.$1.$2, t.$2.$1)
            .withLocalAlias('${t.$1.$2}_as')
        : iir.IIRImport(t.$1.$1, t.$1.$2, t.$2.$1));

Gen<String> _modName() =>
    Gen.oneOf([for (final n in _modNames) Gen.constant(n)]);

Gen<iir.IIRModule> _module() => Gen.tuple3(
            _modName(),
            Gen.tuple2(Gen.list(0, 3, _func()), Gen.list(0, 2, _export())),
            Gen.tuple2(Gen.list(0, 2, _import()), Gen.boolean()))
        .map((t) {
      final m = iir.IIRModule(name: t.$1, language: 'twig');
      for (final f in t.$2.$1) {
        m.functions.add(f);
      }
      m.exports.addAll(t.$2.$2);
      m.imports.addAll(t.$3.$1);
      m.entryPoint = t.$3.$2 ? 'main' : null;
      return m;
    });

Gen<List<iir.IIRModule>> _modules() => Gen.list(0, 3, _module());

String _renderModule(iir.IIRModule m) {
  final buf = StringBuffer('${m.name}|${m.language}|${m.entryPoint}|');
  for (final f in m.functions) {
    buf.write('${f.name}(');
    for (final i in f.instructions) {
      buf.write('${i.op}[');
      for (final s in i.srcs) {
        buf.write('$s,');
      }
      buf.write('];');
    }
    buf.write(')|');
  }
  buf.write('ceiling=${m.strMaxBytes}');
  return buf.toString();
}

String _renderErrors(List<LinkError> errs) =>
    errs.map((e) => e.toString()).join('\n');

void main() {
  group('properties', () {
    test('link is deterministic', () {
      final gen = _modules();
      _check(
        'link determinism',
        checkProperty<List<iir.IIRModule>>(
          BigInt.from(4001),
          PbtOptions(numTests: 200, seed: BigInt.from(4001)),
          (rng) => gen.sample(rng),
          (mods) {
            String a;
            String b;
            try {
              a = 'ok:${_renderModule(link(mods))}';
            } on LinkErrors catch (e) {
              a = 'err:${_renderErrors(e.errors)}';
            } catch (_) {
              return false; // only LinkErrors escapes
            }
            try {
              b = 'ok:${_renderModule(link(mods))}';
            } on LinkErrors catch (e) {
              b = 'err:${_renderErrors(e.errors)}';
            } catch (_) {
              return false;
            }
            return a == b;
          },
        ),
      );
    });

    test('merged modules are self-contained and complete', () {
      final gen = _modules();
      _check(
        'merge shape',
        checkProperty<List<iir.IIRModule>>(
          BigInt.from(4002),
          PbtOptions(numTests: 200, seed: BigInt.from(4002)),
          (rng) => gen.sample(rng),
          (mods) {
            iir.IIRModule merged;
            try {
              merged = link(mods);
            } on LinkErrors {
              return true; // failures carry no shape obligations
            } catch (_) {
              return false;
            }
            // Self-contained.
            if (merged.imports.isNotEmpty || merged.exports.isNotEmpty) {
              return false;
            }
            // Complete: every input function appears exactly once.
            final want = [for (final m in mods) m.functions.length]
                .fold(0, (a, b) => a + b);
            if (merged.functions.length != want) {
              return false;
            }
            // Unique names.
            final names = {for (final f in merged.functions) f.name};
            if (names.length != merged.functions.length) {
              return false;
            }
            // Name/language from the first module (or defaults).
            if (mods.isEmpty) {
              if (merged.name != 'merged' || merged.language != 'unknown') {
                return false;
              }
            } else {
              if (merged.name != mods.first.name ||
                  merged.language != mods.first.language) {
                return false;
              }
            }
            // Entry point resolves inside the merged module.
            if (merged.entryPoint != null &&
                merged.getFunction(merged.entryPoint!) == null) {
              return false;
            }
            return true;
          },
        ),
      );
    });

    test('single clean module links to itself', () {
      // One module, no imports, no entry: same names and bodies,
      // exports/imports cleared.
      final gen =
          Gen.tuple2(_modName(), Gen.list(0, 4, Gen.tuple2(_name(), _type())));
      _check(
        'single identity',
        checkProperty<(String, List<(String, String)>)>(
          BigInt.from(4003),
          PbtOptions(numTests: 200, seed: BigInt.from(4003)),
          (rng) => gen.sample(rng),
          (t) {
            final m = iir.IIRModule(name: t.$1, language: 'twig');
            m.entryPoint = null;
            for (final (n, ty) in t.$2) {
              m.functions.add(iir.IIRFunction(
                  name: n,
                  params: [],
                  returnType: 'void',
                  instructions: [
                    iir.IIRInstr(
                        op: 'const',
                        dest: 'v',
                        srcs: [iir.OpInt(1)],
                        typeHint: ty),
                  ]));
            }
            // Duplicate names would rename; keep this case simple.
            final names = {for (final f in m.functions) f.name};
            if (names.length != m.functions.length) {
              return true;
            }
            final merged = link([m]);
            if (merged.functions.length != m.functions.length) {
              return false;
            }
            for (var i = 0; i < m.functions.length; i++) {
              if (merged.functions[i].name != m.functions[i].name) {
                return false;
              }
              if (merged.functions[i].instructions[0].typeHint !=
                  m.functions[i].instructions[0].typeHint) {
                return false;
              }
            }
            return merged.imports.isEmpty && merged.exports.isEmpty;
          },
        ),
      );
    });

    test('rewrite touches only the slotted name operand', () {
      final gen = Gen.tuple2(_instr(), _name());
      _check(
        'rewrite locality',
        checkProperty<(iir.IIRInstr, String)>(
          BigInt.from(4004),
          PbtOptions(numTests: 300, seed: BigInt.from(4004)),
          (rng) => gen.sample(rng),
          (t) {
            final instr = t.$1;
            final renames = {t.$2: 'renamed'};
            final out = rewriteInstr(instr, renames);
            // Shape preserved.
            if (out.op != instr.op ||
                out.dest != instr.dest ||
                out.typeHint != instr.typeHint ||
                out.srcs.length != instr.srcs.length) {
              return false;
            }
            // Empty renames are the identity.
            final same = rewriteInstr(instr, {});
            if (same.srcs.length != instr.srcs.length) {
              return false;
            }
            for (var i = 0; i < same.srcs.length; i++) {
              if (same.srcs[i] != instr.srcs[i]) {
                return false;
              }
            }
            // At most the slotted operand changed, and only to a
            // mapped name.
            final slot = functionNameSlot(instr.op);
            for (var i = 0; i < out.srcs.length; i++) {
              if (i == slot) {
                continue;
              }
              if (out.srcs[i] != instr.srcs[i]) {
                return false;
              }
            }
            if (slot != null && slot < instr.srcs.length) {
              final before = instr.srcs[slot];
              final after = out.srcs[slot];
              if (after != before &&
                  after != iir.OpVar('renamed') &&
                  after != iir.OpStr('renamed')) {
                return false;
              }
              // Spelling preserved.
              if (before is iir.OpVar &&
                  after is! iir.OpVar &&
                  after != before) {
                return false;
              }
              if (before is iir.OpStr &&
                  after is! iir.OpStr &&
                  after != before) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('merged modules relink cleanly', () {
      // A successful merge is self-contained: linking it alone
      // succeeds and is a fixed point.
      final gen = _modules();
      _check(
        'relink stability',
        checkProperty<List<iir.IIRModule>>(
          BigInt.from(4005),
          PbtOptions(numTests: 200, seed: BigInt.from(4005)),
          (rng) => gen.sample(rng),
          (mods) {
            iir.IIRModule merged;
            try {
              merged = link(mods);
            } on LinkErrors {
              return true;
            } catch (_) {
              return false;
            }
            iir.IIRModule again;
            try {
              again = link([merged]);
            } catch (_) {
              return false; // relink must succeed
            }
            return _renderModule(again) == _renderModule(merged);
          },
        ),
      );
    });
  });
}
