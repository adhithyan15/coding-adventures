/// Module merging — the second pass of the static linker.
///
/// The Dart lane of the reference `merge` module: after resolution
/// verifies every import, [mergeModules] collapses the modules into
/// one — renaming colliding private functions with a
/// `"<module>::"` prefix, rewriting every function-name operand
/// through per-module rename maps, preserving the entry point, and
/// clearing exports/imports so the result is self-contained.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;

import 'resolve.dart';

/// Merge a set of resolved modules into one `IIRModule`.
///
/// [exportMap] is the map from [buildExportMap] and is used to look
/// up the merged name of each exported function.
///
/// # Preconditions
///
/// The caller (`link`) must have run every check in `resolve.dart`
/// and found no errors: every import resolves, module names are
/// unique, each public name has one owner, the entry point resolves
/// in its module, and every function reference is defined or
/// imported. (The reference re-asserts the one-owner rule with a
/// debug-only guard; Dart ports omit debug-only panics, so the guard
/// is documented here instead of coded.)
iir.IIRModule mergeModules(
  List<iir.IIRModule> modules,
  Map<(String, String), ResolvedExport> exportMap,
) {
  // Step 1: Decide the merged name for every function in every module.
  //
  //   a. Claim all *exported* public names first (these must not be
  //      prefixed — external callers know their names).
  //   b. For private functions, prefix with "<module>::" if the bare
  //      name is already taken.
  //
  // The map is keyed by function *identity* (a `Map.identity`),
  // mirroring the reference's pointer keys: duplicate names within
  // or across modules must still map distinctly.
  final mergedNameMap = Map<iir.IIRFunction, String>.identity();
  final globalNames = <String>{};

  // Pass 1a: Claim all exported public names.
  for (final module in modules) {
    for (final export in module.exports) {
      final publicName = export.publicName();
      globalNames.add(publicName);
      // Associate this export's underlying function with the public name.
      final fn = module.getFunction(export.functionName);
      if (fn != null) {
        mergedNameMap[fn] = publicName;
      }
    }
  }

  // Pass 1b: Assign names to private functions.
  //
  // `nextSuffix` remembers, per prefixed base name, where the `$N`
  // search should resume (see `firstFreeSuffix`).
  final nextSuffix = <String, int>{};
  for (final module in modules) {
    for (final fn in module.functions) {
      if (mergedNameMap.containsKey(fn)) {
        continue; // Already named (it's an exported function).
      }
      final String name;
      if (globalNames.contains(fn.name)) {
        // Collision — prefix with module name.
        //
        // If a *different* module already owns a name spelled like
        // `"<module>::<fn>"`, the prefixed name collides a second
        // time; a `$N` counter is appended until a free slot is found
        // so no entry is ever silently overwritten.
        final base = '${module.name}::${fn.name}';
        if (!globalNames.contains(base)) {
          name = base;
        } else {
          // Double-collision: append a counter to guarantee uniqueness.
          name = firstFreeSuffix(base, globalNames, nextSuffix);
        }
      } else {
        name = fn.name;
      }
      globalNames.add(name);
      mergedNameMap[fn] = name;
    }
  }

  // Step 2: Build an import-resolution map for each module:
  //   local_call_name → merged_function_name
  final importRewrite = _buildImportRewrite(modules, exportMap, mergedNameMap);

  // Step 3: Build each module's complete rename map and assemble the
  // merged functions list.
  final mergedFunctions = <iir.IIRFunction>[];
  // The entry point is resolved through the rename map of the module
  // it came from (Step 4), so remember each module's map as we go.
  final moduleRenameMaps = <Map<String, String>>[];
  for (final module in modules) {
    final moduleRewrites =
        _buildModuleRenameMap(module, importRewrite, mergedNameMap);

    for (final fn in module.functions) {
      // Every function was named in pass 1b, so the lookup always
      // hits for maps built from these same modules.
      final mergedFnName = mergedNameMap[fn]!;
      final rewritten = rewriteFunction(fn, mergedFnName, moduleRewrites);
      mergedFunctions.add(rewritten);
    }
    moduleRenameMaps.add(moduleRewrites);
  }

  // Step 4: Preserve entry_point from first module that has one.
  //
  // The entry point is a function *name*, so it is mapped through
  // that module's rename map in case its entry function was renamed.
  // A name the map does not mention is kept: `checkEntryPoint` has
  // already proven it is one of the module's own functions (kept its
  // bare name) or one of its imports (kept its bare public name).
  String? entryPoint;
  for (var i = 0; i < modules.length; i++) {
    final ep = modules[i].entryPoint;
    if (ep != null) {
      entryPoint = moduleRenameMaps[i][ep] ?? ep;
      break;
    }
  }

  // Step 5: Determine the merged module name and language.
  final name = modules.isEmpty ? 'merged' : modules.first.name;
  final language = modules.isEmpty ? 'unknown' : modules.first.language;

  // Step 6: The string ceiling — the linked program gets the tightest
  // of its inputs' ceilings (`None` when none sets one).
  final strMaxBytes = _mergedStrMaxBytes(modules);

  return iir.IIRModule(name: name, language: language)
    ..functions.addAll(mergedFunctions)
    ..entryPoint = entryPoint
    ..release = null
    ..strMaxBytes = strMaxBytes;
}

/// The smallest `strMaxBytes` among [modules], or null when none of
/// them sets one.
int? _mergedStrMaxBytes(List<iir.IIRModule> modules) {
  int? min;
  for (final m in modules) {
    final v = m.strMaxBytes;
    if (v != null && (min == null || v < min)) {
      min = v;
    }
  }
  return min;
}

/// The first name `"{base}\${n}"` (n = 0, 1, 2, …) not in [taken].
///
/// The search always ends (`taken` is finite, so one of the first
/// `taken.length + 1` candidates is free — no safety bound needed).
/// `next` records, per base, where the previous search stopped so a
/// later search for the same base resumes there instead of rescanning.
///
/// Crate-internal in the reference; public here because Dart tests
/// live outside the library.
String firstFreeSuffix(
  String base,
  Set<String> taken,
  Map<String, int> next,
) {
  var counter = next[base] ?? 0;
  while (true) {
    final candidate = '$base\$$counter';
    counter += 1;
    next[base] = counter;
    if (!taken.contains(candidate)) {
      return candidate;
    }
  }
}

/// Build a map `(module_name, local_call_name) → merged_function_name`
/// for every import in every module.
Map<(String, String), String> _buildImportRewrite(
  List<iir.IIRModule> modules,
  Map<(String, String), ResolvedExport> exportMap,
  Map<iir.IIRFunction, String> mergedNameMap,
) {
  final map = <(String, String), String>{};

  for (final module in modules) {
    for (final imp in module.imports) {
      final exportKey = (imp.moduleName, imp.functionName);
      final resolved = exportMap[exportKey];
      if (resolved == null) {
        continue;
      }
      // Look up what the exported function was renamed to. The
      // lookup always hits: every function of these modules was
      // named in pass 1b of `mergeModules`.
      final mergedName = mergedNameMap[resolved.function]!;
      map[(module.name, imp.localName())] = mergedName;
    }
  }

  return map;
}

/// Build the complete `original name → merged name` map for one module.
///
/// Two kinds of name can appear in a function-name operand: a
/// function the module defines (mapped to its merged name), and an
/// import's `localName()` (mapped to the exported function's merged
/// name).
///
/// **Precedence.** Imports are inserted last, so if a module both
/// defines and imports the same bare name the import wins.
///
/// Identity entries (`helper → helper`) are kept out of the map: it
/// keeps `rewriteInstr`'s fast path ("nothing to rename in this
/// module") effective for the common single-module link.
Map<String, String> _buildModuleRenameMap(
  iir.IIRModule module,
  Map<(String, String), String> importRewrite,
  Map<iir.IIRFunction, String> mergedNameMap,
) {
  final renames = <String, String>{};

  // (a) The module's own functions. Inside the module a reference to
  //     a duplicated name means the *first* one (that is what
  //     `getFunction` and the VM's lookup return), so only the first
  //     occurrence of each name decides where references go.
  final seen = <String>{};
  for (final fn in module.functions) {
    if (!seen.add(fn.name)) {
      continue; // a later duplicate — references bind to the first.
    }
    // Every function was named in pass 1b, so the lookup always hits
    // for maps built from these same modules.
    final merged = mergedNameMap[fn]!;
    if (merged != fn.name) {
      renames[fn.name] = merged;
    }
  }

  // (b) Imports — inserted second so they take precedence (see above).
  for (final entry in importRewrite.entries) {
    final (modName, local) = entry.key;
    final merged = entry.value;
    if (modName == module.name) {
      if (merged == local) {
        // An import whose target kept the same bare name must still
        // override a same-named *own* entry from (a).
        renames.remove(local);
      } else {
        renames[local] = merged;
      }
    }
  }

  return renames;
}

/// Produce a new `IIRFunction` with its name replaced by [newName]
/// and every function-name operand naming a key in [renames] updated
/// to the merged name.
///
/// Crate-internal in the reference; public here because Dart tests
/// live outside the library.
iir.IIRFunction rewriteFunction(
  iir.IIRFunction fn,
  String newName,
  Map<String, String> renames,
) {
  final newInstrs = [
    for (final instr in fn.instructions) rewriteInstr(instr, renames)
  ];

  final out = iir.IIRFunction(
    name: newName,
    params: fn.params,
    returnType: fn.returnType,
    instructions: newInstrs,
    registerCount: fn.registerCount,
    callCount: 0, // reset
    feedbackSlots: {},
    sourceMap: fn.sourceMap,
    paramRefinements: fn.paramRefinements,
    returnRefinement: fn.returnRefinement,
  );
  // The constructor re-infers the tier; the merge preserves it.
  out.typeStatus = fn.typeStatus;
  return out;
}

/// Which source operand of [op] holds a **function name**, if any.
///
/// | Op | Slot |
/// |----|------|
/// | `call`, `alloc_closure`, `task_spawn` | `srcs[0]` |
/// | `group_spawn` | `srcs[1]` |
///
/// Anything not listed is *data* and must never be renamed.
/// Crate-internal in the reference; public here because Dart tests
/// live outside the library (and `resolve.dart` uses it).
int? functionNameSlot(String op) => switch (op) {
      'call' || 'alloc_closure' || 'task_spawn' => 0,
      'group_spawn' => 1,
      _ => null,
    };

/// The function name [instr] refers to, if it has a function-name
/// slot holding a name.
///
/// Both spellings count — `Var` (`call`, the spawns) and `Str`
/// (`alloc_closure`). A slot holding anything else (an integer, a
/// missing operand) names no function.
///
/// Crate-internal in the reference; public here because Dart tests
/// live outside the library (and `resolve.dart` uses it).
String? functionNameOperand(iir.IIRInstr instr) {
  final slot = functionNameSlot(instr.op);
  if (slot == null || slot >= instr.srcs.length) {
    return null;
  }
  final operand = instr.srcs[slot];
  if (operand is iir.OpVar) {
    return operand.name;
  }
  if (operand is iir.OpStr) {
    return operand.value;
  }
  return null;
}

/// Rewrite the function-name operand of [instr] if it appears in [renames].
///
/// Both operand spellings are accepted and the original spelling is
/// preserved. Instructions without a function-name slot are returned
/// unchanged (as a copy).
///
/// Crate-internal in the reference; public here because Dart tests
/// live outside the library.
iir.IIRInstr rewriteInstr(
  iir.IIRInstr instr,
  Map<String, String> renames,
) {
  if (renames.isEmpty) {
    return _copyInstr(instr);
  }
  final slot = functionNameSlot(instr.op);
  if (slot == null) {
    return _copyInstr(instr);
  }
  final iir.Operand? renamed;
  if (slot < instr.srcs.length) {
    final current = instr.srcs[slot];
    if (current is iir.OpVar && renames.containsKey(current.name)) {
      renamed = iir.OpVar(renames[current.name]!);
    } else if (current is iir.OpStr && renames.containsKey(current.value)) {
      renamed = iir.OpStr(renames[current.value]!);
    } else {
      renamed = null;
    }
  } else {
    renamed = null;
  }
  if (renamed == null) {
    return _copyInstr(instr);
  }
  // Only the one operand changes; every profiling / deopt field of
  // the original instruction stays intact.
  final newSrcs = List<iir.Operand>.of(instr.srcs);
  newSrcs[slot] = renamed;
  return _copyInstr(instr, newSrcs);
}

/// Copy [instr], preserving every field.
iir.IIRInstr _copyInstr(iir.IIRInstr instr, [List<iir.Operand>? srcs]) {
  final out = iir.IIRInstr(
    op: instr.op,
    dest: instr.dest,
    srcs: srcs ?? instr.srcs,
    typeHint: instr.typeHint,
    mayAlloc: instr.mayAlloc,
    observedSlot: instr.observedSlot,
    observedType: instr.observedType,
    observationCount: instr.observationCount,
    deoptAnchor: instr.deoptAnchor,
    icSlot: instr.icSlot,
  );
  return out;
}
