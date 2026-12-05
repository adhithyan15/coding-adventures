/// Import/export resolution — the first pass of the static linker.
///
/// The Dart lane of the reference `resolve` module: [buildExportMap]
/// constructs the `(module_name, public_name)` lookup table,
/// [resolveImports] checks every import against it, and the
/// link-wide sanity checks guard the names the merge pass would
/// otherwise bind to the wrong function.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;

import 'error.dart';
import 'merge.dart';

/// A resolved export: which module owns it and the function itself.
class ResolvedExport {
  /// Create a resolved export.
  const ResolvedExport({
    required this.exportingModule,
    required this.function,
  });

  /// The name of the module that owns the export.
  final String exportingModule;

  /// The exported function.
  final iir.IIRFunction function;
}

/// Build an export map from a set of modules.
///
/// Returns a record with the `map` (`(module_name, public_name)` →
/// [ResolvedExport]) and the `errors` found: one [DuplicateExport]
/// per key seen twice, and one [ConflictingExport] per public name
/// claimed by a second, *different* module.
({Map<(String, String), ResolvedExport> map, List<LinkError> errors})
    buildExportMap(List<iir.IIRModule> modules) {
  final map = <(String, String), ResolvedExport>{};
  final errors = <LinkError>[];
  // public name → name of the module that claimed it first. Comparing
  // module *names* (not slice positions) keeps the two error kinds
  // disjoint: same-named modules collide on the map key above and are
  // reported as `DuplicateExport` (plus `DuplicateModuleName` from
  // `checkModuleNames`), never also as `ConflictingExport`.
  final ownerOf = <String, String>{};

  for (final module in modules) {
    // If the module has no explicit exports, it exports *nothing* —
    // functions are private by default.
    for (final export in module.exports) {
      final key = (module.name, export.publicName());
      if (map.containsKey(key)) {
        errors.add(DuplicateExport(
          moduleName: module.name,
          functionName: export.publicName(),
        ));
        // Keep the first definition in the map so we continue
        // resolving later imports and can report more errors.
        continue;
      }
      // A public name has exactly one owner across the whole link. We
      // still insert the second module's entry below so imports of it
      // resolve and the user sees only the real problem, not a cascade
      // of `Unresolved` errors.
      final first = ownerOf[export.publicName()];
      if (first != null) {
        if (first != module.name) {
          errors.add(ConflictingExport(
            functionName: export.publicName(),
            firstModule: first,
            secondModule: module.name,
          ));
        }
      } else {
        ownerOf[export.publicName()] = module.name;
      }
      // The validator already checked that function_name exists, so the
      // null case is a belt-and-suspenders fallback.
      final fn = module.getFunction(export.functionName);
      if (fn != null) {
        map[key] = ResolvedExport(
          exportingModule: module.name,
          function: fn,
        );
      }
    }
  }

  return (map: map, errors: errors);
}

/// Report every module name that appears more than once in [modules].
///
/// One [DuplicateModuleName] per distinct repeated name, in input
/// order — three modules called `util` are one problem, not two.
List<LinkError> checkModuleNames(List<iir.IIRModule> modules) {
  final seen = <String>{};
  final reported = <String>{};
  final errors = <LinkError>[];
  for (final module in modules) {
    if (!seen.add(module.name) && reported.add(module.name)) {
      errors.add(DuplicateModuleName(module.name));
    }
  }
  return errors;
}

/// Check that the merged module's entry point resolves inside its module.
///
/// The merged entry point comes from the first module (input order)
/// whose `entryPoint` is set; later modules' entry points are ignored
/// and not checked. The name resolves when the module defines a
/// function with that name or imports one under that local name.
LinkError? checkEntryPoint(List<iir.IIRModule> modules) {
  iir.IIRModule? module;
  String? entry;
  for (final m in modules) {
    if (m.entryPoint != null) {
      module = m;
      entry = m.entryPoint;
      break;
    }
  }
  if (module == null || entry == null) {
    return null;
  }
  final defined = module.getFunction(entry) != null;
  final imported = module.imports.any((i) => i.localName() == entry);
  if (defined || imported) {
    return null;
  }
  return UnresolvedEntryPoint(
    moduleName: module.name,
    entryPoint: entry,
  );
}

/// Check that every function reference names something its module may use.
///
/// A *function reference* is the operand in a function-name slot
/// (`call` callee, `alloc_closure` body, spawn target). Inside a
/// module such a name may be a function the module defines or the
/// local name of one of its imports; anything else is [UndeclaredCall].
/// Each `(module, function, name)` is reported once.
List<LinkError> checkFunctionReferences(List<iir.IIRModule> modules) {
  final errors = <LinkError>[];
  for (final module in modules) {
    final visible = <String>{
      for (final f in module.functions) f.name,
      for (final i in module.imports) i.localName(),
    };
    for (final function in module.functions) {
      final reported = <String>{};
      for (final instr in function.instructions) {
        final callee = functionNameOperand(instr);
        if (callee == null) {
          continue;
        }
        if (!visible.contains(callee) && reported.add(callee)) {
          errors.add(UndeclaredCall(
            inModule: module.name,
            inFunction: function.name,
            callee: callee,
          ));
        }
      }
    }
  }
  return errors;
}

/// Resolve all imports in [modules] against [exportMap].
///
/// Returns the list of errors (empty = all imports satisfied). Each
/// import is matched by `(module_name, function_name)`; when found
/// and annotated, its types are checked against the exporter's
/// signature.
List<LinkError> resolveImports(
  List<iir.IIRModule> modules,
  Map<(String, String), ResolvedExport> exportMap,
) {
  final errors = <LinkError>[];

  for (final module in modules) {
    for (final imp in module.imports) {
      _checkImport(module, imp, exportMap, errors);
    }
  }

  return errors;
}

/// Verify that all imports in [module] are satisfied by [providers].
///
/// This is the `verify_imports` entry point — it does not merge
/// anything. Used by the REPL to pre-flight an import before linking.
List<LinkError> verifyImportsAgainst(
  iir.IIRModule module,
  List<iir.IIRModule> providers,
) {
  final built = buildExportMap(providers);
  final errors = built.errors;
  for (final imp in module.imports) {
    _checkImport(module, imp, built.map, errors);
  }
  return errors;
}

void _checkImport(
  iir.IIRModule importingModule,
  iir.IIRImport imp,
  Map<(String, String), ResolvedExport> exportMap,
  List<LinkError> errors,
) {
  final key = (imp.moduleName, imp.functionName);
  final resolved = exportMap[key];
  if (resolved == null) {
    errors.add(Unresolved(
      importingModule: importingModule.name,
      importModule: imp.moduleName,
      importFunction: imp.functionName,
    ));
  } else {
    // Type-check only when the import carries annotations.
    _checkTypes(importingModule, imp, resolved, errors);
  }
}

void _checkTypes(
  iir.IIRModule importingModule,
  iir.IIRImport imp,
  ResolvedExport resolved,
  List<LinkError> errors,
) {
  // Skip type checking if the import says "don't check".
  if (imp.paramTypes.isEmpty && imp.returnType == 'any') {
    return;
  }

  final fn = resolved.function;

  // Parameter type check: only if the import specifies param types.
  if (imp.paramTypes.isNotEmpty) {
    final actual = [for (final p in fn.params) p.$2];
    if (!_strListsEqual(imp.paramTypes, actual)) {
      errors.add(TypeMismatch(
        importingModule: importingModule.name,
        exportingModule: resolved.exportingModule,
        function: imp.functionName,
        expected: imp.paramTypes,
        actual: actual,
      ));
    }
  }

  // Return type check: only if the import specifies a concrete type.
  if (imp.returnType != 'any' && imp.returnType != fn.returnType) {
    // A return mismatch alongside a param mismatch is still reported
    // separately so the user sees the full picture.
    errors.add(TypeMismatch(
      importingModule: importingModule.name,
      exportingModule: resolved.exportingModule,
      function: imp.functionName,
      expected: [imp.returnType],
      actual: [fn.returnType],
    ));
  }
}

bool _strListsEqual(List<String> a, List<String> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}
