/// `checkModule` — validation pass over an `IIRModule`.
///
/// The Dart lane of the reference `check` module.
///
/// This pass **reads** the module but never modifies it. It is
/// deliberately lenient with `"any"` instructions — they produce
/// neither errors nor warnings. Only instructions whose `type_hint`
/// is not `"any"` and not a valid concrete type are flagged.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;

import 'errors.dart';
import 'report.dart';
import 'tier.dart';

/// Validate the type annotations in [module] without modifying it.
///
/// Returns a [TypeCheckReport] with the module's typing tier and any
/// errors found. The report's `inferredTypes` is always empty — run
/// `inferTypesMut` first if you want inference.
TypeCheckReport checkModule(iir.IIRModule module) {
  final errors = <TypeCheckError>[];
  var totalDataInstrs = 0;
  var typedDataInstrs = 0;

  for (final func in module.functions) {
    // SSA map: dest variable → concrete type_hint (only concrete stored).
    final srcTypes = <String, String>{};

    for (var idx = 0; idx < func.instructions.length; idx++) {
      final instr = func.instructions[idx];
      final op = instr.op;
      final typeHint = instr.typeHint;

      // ── Count data-flow instructions ──────────────────────────────
      if (_isDataOp(op) && instr.dest != null) {
        totalDataInstrs += 1;
        if (iir.isConcreteType(typeHint)) {
          typedDataInstrs += 1;
        }
      }

      // ── Validate conditional-branch condition is bool (runs even for
      //    "any" branch instructions because the first *source* variable
      //    may be concretely typed) ──────────────────────────────────
      if (_isConditionalBranch(op) && instr.srcs.isNotEmpty) {
        final condType = _operandType(instr.srcs[0], srcTypes);
        if (condType != null && condType != 'bool') {
          errors.add(
            TypeCheckError(
              fnName: func.name,
              instrIdx: idx,
              kind: ErrorKind.ConditionNotBool,
              message: "op '$op': condition operand has type "
                  "'$condType', expected 'bool'",
            ),
          );
        }
      }

      // ── Skip untyped instructions — nothing more to validate ───────
      if (typeHint == iir.dynamicType) {
        continue;
      }

      // ── Validate the type_hint string itself ──────────────────────
      if (!iir.isConcreteType(typeHint) && typeHint != 'void') {
        errors.add(
          TypeCheckError(
            fnName: func.name,
            instrIdx: idx,
            kind: ErrorKind.InvalidType,
            message: "op '$op': type_hint '$typeHint' is not 'any', "
                "'void', or a concrete type",
          ),
        );
        // Don't attempt further checks — type is broken.
        continue;
      }

      // ── Record the destination type for downstream instructions ───
      final dest = instr.dest;
      if (dest != null && iir.isConcreteType(typeHint)) {
        srcTypes[dest] = typeHint;
      }

      // ── Validate binary-op operand consistency ────────────────────
      if (_isBinaryDataOp(op) && instr.srcs.length >= 2) {
        final a = _operandType(instr.srcs[0], srcTypes);
        final b = _operandType(instr.srcs[1], srcTypes);
        if (a != null && b != null && a != b) {
          errors.add(
            TypeCheckError(
              fnName: func.name,
              instrIdx: idx,
              kind: ErrorKind.TypeMismatch,
              message: "op '$op': src[0] is '$a' but src[1] is '$b' — "
                  'types must agree',
            ),
          );
        }
      }
    }
  }

  final typedFraction =
      totalDataInstrs == 0 ? 0.0 : typedDataInstrs / totalDataInstrs;

  return TypeCheckReport(
    tier: TypingTier.fromFraction(typedFraction),
    typedFraction: typedFraction,
    errors: errors,
    warnings: [],
    inferredTypes: {},
  );
}

/// Compute the typing-tier fraction without producing errors.
///
/// The reference keeps this `pub(crate)` for future internal use; Dart
/// has no crate-privacy, so it is public here.
double measureTier(iir.IIRModule module) {
  var total = 0;
  var typed = 0;
  for (final func in module.functions) {
    for (final instr in func.instructions) {
      if (_isDataOp(instr.op) && instr.dest != null) {
        total += 1;
        if (iir.isConcreteType(instr.typeHint)) {
          typed += 1;
        }
      }
    }
  }
  return total == 0 ? 0.0 : typed / total;
}

/// Data-flow ops (have a destination register and a meaningful type).
bool _isDataOp(String op) => switch (op) {
      'jmp' ||
      'jmp_if_true' ||
      'jmp_if_false' ||
      'label' ||
      'ret_void' =>
        false,
      _ => true,
    };

/// Binary arithmetic/bitwise/comparison ops requiring operand agreement.
bool _isBinaryDataOp(String op) => switch (op) {
      'add' ||
      'sub' ||
      'mul' ||
      'div' ||
      'mod' ||
      'and' ||
      'or' ||
      'xor' ||
      'shl' ||
      'shr' ||
      'cmp_eq' ||
      'cmp_ne' ||
      'cmp_lt' ||
      'cmp_le' ||
      'cmp_gt' ||
      'cmp_ge' =>
        true,
      _ => false,
    };

/// Conditional branch ops requiring a bool condition.
bool _isConditionalBranch(String op) =>
    op == 'jmp_if_true' || op == 'jmp_if_false';

/// Look up the concrete type of an operand in the SSA map.
///
/// Returns `null` for immediates and for variables not yet in the map.
String? _operandType(iir.Operand operand, Map<String, String> srcTypes) =>
    switch (operand) {
      iir.OpVar(:final name) => srcTypes[name],
      // Immediates carry no SSA type. Str is a compile-time string name
      // and Bytes a raw-byte str_const literal — not typed SSA values.
      _ => null,
    };
