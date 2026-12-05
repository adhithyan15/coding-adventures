/// `IIRFunction` — a named, parameterised sequence of `IIRInstr`.
///
/// The Dart lane of the reference `function` module.
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart'
    as rlt;

import 'instr.dart';
import 'opcodes.dart' show isConcreteType;
import 'source_loc.dart';

// ---------------------------------------------------------------------------
// FunctionTypeStatus
// ---------------------------------------------------------------------------

/// Compilation tier based on how much type information is available.
enum FunctionTypeStatus {
  /// All parameters and all instruction `type_hint`s are concrete types.
  FullyTyped,

  /// Some instructions are typed; others use `"any"`.
  PartiallyTyped,

  /// No static types; all type information must come from profiling.
  Untyped,
}

// ---------------------------------------------------------------------------
// IIRFunction
// ---------------------------------------------------------------------------

/// A single function in an `IIRModule`.
class IIRFunction {
  /// Create a new function with default profiling fields.
  IIRFunction(
      {required this.name,
      required List<(String, String)> params,
      required this.returnType,
      required List<IIRInstr> instructions,
      this.registerCount = 8,
      this.callCount = 0,
      Map<int, int>? feedbackSlots,
      List<SourceLoc>? sourceMap,
      List<rlt.RefinedType?>? paramRefinements,
      this.returnRefinement})
      : params = List.of(params),
        instructions = List.of(instructions),
        feedbackSlots = feedbackSlots ?? {},
        sourceMap = sourceMap ?? [],
        paramRefinements = paramRefinements ?? [],
        typeStatus = _inferStatus(params, instructions);

  /// Constructs an `IIRFunction` with empty/sensible defaults.
  IIRFunction.empty()
      : name = '',
        params = [],
        returnType = 'any',
        instructions = [],
        registerCount = 8,
        typeStatus = FunctionTypeStatus.Untyped,
        callCount = 0,
        feedbackSlots = {},
        sourceMap = [],
        paramRefinements = [],
        returnRefinement = null;

  /// The function name.
  String name;

  /// Ordered list of `(param_name, type_hint)` pairs.
  final List<(String, String)> params;

  /// Declared return type (`"u8"`, `"void"`, `"any"`, …).
  String returnType;

  /// The body of the function as a flat list of `IIRInstr`.
  final List<IIRInstr> instructions;

  /// Number of VM registers this function uses (including parameters).
  int registerCount;

  /// Compilation tier.
  FunctionTypeStatus typeStatus;

  /// Incremented by `vm-core` on each interpreted call.
  int callCount;

  /// Optional: `slot_index → iir_instr_index` mapping.
  final Map<int, int> feedbackSlots;

  /// Per-instruction source positions, in lockstep with [instructions].
  final List<SourceLoc> sourceMap;

  /// Per-parameter refinement type annotations, in lockstep with [params].
  final List<rlt.RefinedType?> paramRefinements;

  /// Optional refinement type annotation for the return value.
  rlt.RefinedType? returnRefinement;

  /// Return just the parameter names in order.
  List<String> paramNames() => [for (final (n, _) in params) n];

  /// Return just the parameter type hints in order.
  List<String> paramTypes() => [for (final (_, t) in params) t];

  /// Derive the type status from params and instruction type hints.
  FunctionTypeStatus inferTypeStatus() => _inferStatus(params, instructions);

  /// Return the instruction index of the named label, or null.
  int? labelIndex(String labelName) {
    for (var i = 0; i < instructions.length; i++) {
      final instr = instructions[i];
      if (instr.op == 'label' &&
          instr.srcs.isNotEmpty &&
          instr.srcs.first.asVar() == labelName) {
        return i;
      }
    }
    return null;
  }

  @override
  String toString() {
    final paramsText = params.map((p) => '${p.$1}: ${p.$2}').join(', ');
    final status = switch (typeStatus) {
      FunctionTypeStatus.FullyTyped => 'FullyTyped',
      FunctionTypeStatus.PartiallyTyped => 'PartiallyTyped',
      FunctionTypeStatus.Untyped => 'Untyped',
    };
    return 'fn $name($paramsText) -> $returnType '
        '[${instructions.length} instrs, $status]';
  }
}

FunctionTypeStatus _inferStatus(
    List<(String, String)> params, List<IIRInstr> instructions) {
  final allHints = [
    for (final (_, t) in params) t,
    for (final i in instructions) i.typeHint,
  ];

  if (allHints.isEmpty) {
    return FunctionTypeStatus.Untyped;
  }

  final typed = allHints.where(isConcreteType).length;
  if (typed == 0) {
    return FunctionTypeStatus.Untyped;
  } else if (typed == allHints.length) {
    return FunctionTypeStatus.FullyTyped;
  } else {
    return FunctionTypeStatus.PartiallyTyped;
  }
}
