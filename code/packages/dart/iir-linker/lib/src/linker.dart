/// `IIRLinker` — the public stateful linker facade.
///
/// The Dart lane of the reference `linker` module. Most callers want
/// the free functions [link] and [linkStrict]; the [IIRLinker] struct
/// API is provided for consistency with the reference.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;

import 'error.dart';
import 'merge.dart';
import 'resolve.dart';

/// Static-link [modules] into one merged module.
///
/// 0. Check that every module name is unique.
/// 1. Build the export map, checking single ownership per public name.
/// 2. Resolve every import (type-checking annotated ones), check the
///    entry point, and check every function reference.
/// 3. Merge all functions, renaming collisions and rewriting
///    function-name operands.
///
/// Throws [LinkErrors] carrying every error found, or returns the
/// merged, self-contained module.
iir.IIRModule link(List<iir.IIRModule> modules) =>
    const IIRLinker().link(modules);

/// Link-and-fail-fast variant — throws the first error found.
///
/// Collects all errors via [link] and throws the first.
iir.IIRModule linkStrict(List<iir.IIRModule> modules) {
  try {
    return link(modules);
  } on LinkErrors catch (e) {
    // Never empty when link throws.
    throw e.errors.first;
  }
}

/// Verify that all imports in [module] are satisfied by [providers].
///
/// Does **not** merge or rewrite — useful for pre-flight checking
/// before committing to a full link. Returns the (possibly empty)
/// error list.
List<LinkError> verifyImports(
  iir.IIRModule module,
  List<iir.IIRModule> providers,
) =>
    verifyImportsAgainst(module, providers);

/// Stateful linker. Holds no long-lived state between calls.
class IIRLinker {
  /// Create a linker.
  const IIRLinker();

  /// Link [modules] into one merged module. Same algorithm as [link].
  iir.IIRModule link(List<iir.IIRModule> modules) {
    // Step 0: Module names must be unique.
    final allErrors = checkModuleNames(modules);

    // Step 1: Build export map (DuplicateExport, ConflictingExport).
    final built = buildExportMap(modules);
    allErrors.addAll(built.errors);

    // Step 2: Resolve imports (Unresolved, TypeMismatch).
    allErrors.addAll(resolveImports(modules, built.map));

    // Step 2b: The entry point must resolve inside its own module.
    final entryError = checkEntryPoint(modules);
    if (entryError != null) {
      allErrors.add(entryError);
    }

    // Step 2c: Every function reference must name a function the
    // module defines or imports (UndeclaredCall).
    allErrors.addAll(checkFunctionReferences(modules));

    if (allErrors.isNotEmpty) {
      throw LinkErrors(allErrors);
    }

    // Step 3: Merge.
    return mergeModules(modules, built.map);
  }
}
