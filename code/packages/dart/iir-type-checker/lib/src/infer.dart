/// Type-inference pass — populates `type_hint` on instructions that
/// currently carry `"any"`.
///
/// The Dart lane of the reference `infer` module.
///
/// A mutating SSA-propagation algorithm with fixed-point iteration:
/// rules R5–R8 depend on source types that may themselves be inferred,
/// so the pass repeats until no new types are inferred.
///
/// Inference rules (in precedence order):
///
/// | Rule | Trigger | Inferred type |
/// |------|---------|---------------|
/// | R1 const-int | `const dest, Int(n)` with `"any"` | `"i64"` |
/// | R2 const-float | `const dest, Float(f)` with `"any"` | `"f64"` |
/// | R3 const-bool | `const dest, Bool(b)` with `"any"` | `"bool"` |
/// | R4 cmp-bool | `cmp_* dest, [a, b]` with `"any"` | `"bool"` |
/// | R5 arith-same | `add/sub/mul/div/mod` with same-typed srcs | same type |
/// | R6 bitwise-same | `and/or/xor/shl/shr` with same-typed srcs | same type |
/// | R7 unary-passthrough | `neg/not dest, [a]` with typed `a` | type of `a` |
/// | R8 ssa-copy | `load_reg`/`store_reg` with typed var src | type of src |
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;

/// Run the inference pass over every function in [module], mutating
/// `type_hint` on instructions that were previously `"any"`.
///
/// Returns the map of **all** added hints (dest variable → inferred
/// type) across every function. Names from different functions may
/// collide; the map reflects the last write.
Map<String, String> inferTypesMut(iir.IIRModule module) {
  final allInferred = <String, String>{};
  for (final func in module.functions) {
    allInferred.addAll(_inferFunction(func));
  }
  return allInferred;
}

/// Infer types for one function's instructions, mutating them in place.
///
/// Returns the dest → type map for every instruction this call annotated.
Map<String, String> _inferFunction(iir.IIRFunction func) {
  // SSA map: dest var → concrete type. Populated incrementally.
  final env = <String, String>{};
  final newlyInferred = <String, String>{};

  // Seed env with already-typed instructions.
  for (final instr in func.instructions) {
    final dest = instr.dest;
    if (dest != null && iir.isConcreteType(instr.typeHint)) {
      env[dest] = instr.typeHint;
    }
  }

  // Fixed-point: keep passing until no new inferences.
  while (true) {
    var changed = false;

    for (final instr in func.instructions) {
      // Only consider instructions that are currently untyped.
      if (instr.typeHint != iir.dynamicType) {
        continue;
      }

      final dest = instr.dest;
      if (dest == null) {
        continue; // void-result instruction — nothing to infer
      }

      final inferred = _inferSingle(instr, env);

      if (inferred != null) {
        instr.typeHint = inferred;
        env[dest] = inferred;
        newlyInferred[dest] = inferred;
        changed = true;
      }
    }

    if (!changed) {
      break;
    }
  }

  return newlyInferred;
}

/// Try to infer the type for a single instruction.
///
/// Returns the concrete type string when one can be determined, or
/// `null` when the instruction remains unresolvable.
String? _inferSingle(iir.IIRInstr instr, Map<String, String> env) {
  final op = instr.op;

  // R1–R3: constant literals ──────────────────────────────────────────
  if (op == 'const' && instr.srcs.isNotEmpty) {
    return switch (instr.srcs.first) {
      iir.OpInt() => 'i64',
      iir.OpFloat() => 'f64',
      iir.OpBool() => 'bool',
      // Symbolic constants, compile-time string names, and raw-byte
      // literals carry no inferable value type.
      _ => null,
    };
  }

  // R4: comparisons always produce bool ───────────────────────────────
  if (_isCmpOp(op)) {
    return 'bool';
  }

  // R5 / R6: binary arithmetic / bitwise from same-typed srcs ─────────
  if ((_isArithOp(op) || _isBitwiseOp(op)) && instr.srcs.length >= 2) {
    final a = _resolveOperandType(instr.srcs[0], env);
    final b = _resolveOperandType(instr.srcs[1], env);
    if (a != null && b != null && a == b) {
      return a;
    }
  }

  // R7: unary passthrough ─────────────────────────────────────────────
  if (_isUnaryOp(op) && instr.srcs.isNotEmpty) {
    final ty = _resolveOperandType(instr.srcs.first, env);
    if (ty != null) {
      return ty;
    }
  }

  // R8: SSA copy (load_reg / store_reg with a variable source) ───────
  if ((op == 'load_reg' || op == 'store_reg') && instr.srcs.isNotEmpty) {
    final first = instr.srcs.first;
    if (first is iir.OpVar) {
      final ty = env[first.name];
      if (ty != null) {
        return ty;
      }
    }
  }

  return null;
}

/// Resolve the concrete type of an operand using the SSA env.
///
/// `Var(name)` looks up the env; immediates have well-known types
/// (`Int` → `"i64"`, `Float` → `"f64"`, `Bool` → `"bool"`).
/// Returns `null` when the variable is not yet typed.
String? _resolveOperandType(iir.Operand operand, Map<String, String> env) =>
    switch (operand) {
      iir.OpVar(:final name) => env[name],
      iir.OpInt() => 'i64',
      iir.OpFloat() => 'f64',
      iir.OpBool() => 'bool',
      // Str is a compile-time string literal; Bytes belongs to
      // str_const, whose result type comes from the op, not the operand.
      _ => null,
    };

bool _isCmpOp(String op) => switch (op) {
      'cmp_eq' ||
      'cmp_ne' ||
      'cmp_lt' ||
      'cmp_le' ||
      'cmp_gt' ||
      'cmp_ge' =>
        true,
      _ => false,
    };

bool _isArithOp(String op) => switch (op) {
      'add' || 'sub' || 'mul' || 'div' || 'mod' => true,
      _ => false,
    };

bool _isBitwiseOp(String op) => switch (op) {
      'and' || 'or' || 'xor' || 'shl' || 'shr' => true,
      _ => false,
    };

bool _isUnaryOp(String op) => op == 'neg' || op == 'not';
