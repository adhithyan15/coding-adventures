/// `IIRInstr` — the single instruction of InterpreterIR.
///
/// The Dart lane of the reference `instr` module.
library;

import 'dart:convert';

import 'debug_escape.dart';
import 'opcodes.dart' show isConcreteType, polymorphicType;
import 'slot_state.dart';

// ---------------------------------------------------------------------------
// Operand
// ---------------------------------------------------------------------------

/// A source operand for an IIR instruction.
sealed class Operand {
  const Operand();

  /// Return the variable name if this is a [OpVar] operand, else null.
  String? asVar() => switch (this) {
        OpVar(:final name) => name,
        _ => null,
      };

  /// Return the string literal if this is a [OpStr] operand, else null.
  String? asStrLit() => switch (this) {
        OpStr(:final value) => value,
        _ => null,
      };

  /// Return the bytes of a string literal — a [OpStr] (its UTF-8) or a
  /// [OpBytes] (as given) — else null.
  List<int>? asLitBytes() => switch (this) {
        OpStr(:final value) => utf8.encode(value),
        OpBytes(:final bytes) => bytes,
        _ => null,
      };

  @override
  String toString() {
    switch (this) {
      case OpVar(:final name):
        return name;
      case OpInt(:final value):
        return value.toString();
      case OpFloat(:final value):
        return formatF64(value);
      case OpBool(:final value):
        return value.toString();
      case OpStr(:final value):
        return '"$value"';
      case OpBytes(:final bytes):
        final out = StringBuffer('b"');
        _writeByteLiteral(out, bytes);
        out.write('"');
        return out.toString();
    }
  }
}

/// A reference to a named variable (looked up in the register file).
final class OpVar extends Operand {
  const OpVar(this.name);

  final String name;

  @override
  bool operator ==(Object other) => other is OpVar && other.name == name;

  @override
  int get hashCode => Object.hash(0, name);
}

/// A signed integer immediate (covers all of u8/u16/u32/u64 via sign-extension).
final class OpInt extends Operand {
  const OpInt(this.value);

  /// A 64-bit signed value, exactly like the reference's `i64`.
  final int value;

  @override
  bool operator ==(Object other) => other is OpInt && other.value == value;

  @override
  int get hashCode => Object.hash(1, value);
}

/// An IEEE 754 double-precision float immediate.
final class OpFloat extends Operand {
  const OpFloat(this.value);

  final double value;

  @override
  bool operator ==(Object other) => other is OpFloat && other.value == value;

  @override
  int get hashCode => Object.hash(2, value);
}

/// A boolean immediate.
final class OpBool extends Operand {
  const OpBool(this.value);

  final bool value;

  @override
  bool operator ==(Object other) => other is OpBool && other.value == value;

  @override
  int get hashCode => Object.hash(3, value);
}

/// A compile-time string literal.
///
/// Distinct from [OpVar] — backends must NOT look this up in the
/// register file.
final class OpStr extends Operand {
  const OpStr(this.value);

  final String value;

  @override
  bool operator ==(Object other) => other is OpStr && other.value == value;

  @override
  int get hashCode => Object.hash(4, value);
}

/// A raw-byte string literal: a byte string that need not be UTF-8.
///
/// Legal only as `str_const`'s literal.
final class OpBytes extends Operand {
  OpBytes(List<int> bytes) : bytes = List<int>.of(bytes);

  final List<int> bytes;

  @override
  bool operator ==(Object other) {
    if (other is! OpBytes || other.bytes.length != bytes.length) {
      return false;
    }
    for (var i = 0; i < bytes.length; i++) {
      if (other.bytes[i] != bytes[i]) {
        return false;
      }
    }
    return true;
  }

  @override
  int get hashCode => Object.hash(5, Object.hashAll(bytes));
}

/// Write [bytes] as the body of a `b"…"` literal: printable ASCII as
/// itself (with `"` and `\` escaped), every other byte as `\xNN`.
void _writeByteLiteral(StringBuffer out, List<int> bytes) {
  for (final b in bytes) {
    if (b == 0x22) {
      out.write('\\"');
    } else if (b == 0x5C) {
      out.write('\\\\');
    } else if (b >= 0x20 && b <= 0x7E) {
      out.writeCharCode(b);
    } else {
      out.write('\\x${b.toRadixString(16).padLeft(2, '0')}');
    }
  }
}

/// Format a double exactly like Rust's `{}` Display: shortest
/// round-trip digits, never scientific notation, bare integers for
/// integral values, `inf`/`-inf`/`NaN` for the specials.
String formatF64(double v) {
  if (v.isNaN) {
    return 'NaN';
  }
  if (v == double.infinity) {
    return 'inf';
  }
  if (v == double.negativeInfinity) {
    return '-inf';
  }
  var s = v.toString();
  // Expand scientific notation (Rust Display never uses exponents).
  final e = s.indexOf('e');
  if (e >= 0) {
    var mantissa = s.substring(0, e);
    final exp = int.parse(s.substring(e + 1));
    var sign = '';
    if (mantissa.startsWith('-')) {
      sign = '-';
      mantissa = mantissa.substring(1);
    }
    final dot = mantissa.indexOf('.');
    var digits = dot < 0 ? mantissa : mantissa.replaceFirst('.', '');
    var point = (dot < 0 ? mantissa.length : dot) + exp;
    if (point <= 0) {
      digits = '${'0' * -point}$digits';
      point = 0;
    }
    while (digits.length < point) {
      digits += '0';
    }
    if (point == 0) {
      s = '${sign}0.$digits';
    } else if (point == digits.length) {
      s = '$sign$digits';
    }
    // Unreachable with Dart's number formatting (exponent mantissas
    // always carry one leading digit, so the point lands at an end);
    // kept so the expander stays total. The differential verifies
    // float display against the reference on random bit patterns.
    // coverage:ignore-start
    else {
      s = '$sign${digits.substring(0, point)}.${digits.substring(point)}';
    }
    // coverage:ignore-end
  }
  // Strip a redundant ".0" (Rust prints integral floats bare).
  if (s.endsWith('.0')) {
    s = s.substring(0, s.length - 2);
  }
  return s;
}

String _formatOperand(Operand op) => op.toString();

// ---------------------------------------------------------------------------
// IIRInstr
// ---------------------------------------------------------------------------

/// A single InterpreterIR instruction.
class IIRInstr {
  /// Create a new instruction with all profiling fields reset.
  IIRInstr(
      {required this.op,
      this.dest,
      required List<Operand> srcs,
      required this.typeHint,
      this.mayAlloc = false,
      this.observedSlot,
      this.observedType,
      this.observationCount = 0,
      this.deoptAnchor,
      this.icSlot})
      : srcs = List<Operand>.of(srcs);

  /// Instruction mnemonic, e.g. `"add"`, `"jmp"`, `"ret"`.
  String op;

  /// Name of the SSA variable produced, or null for void instructions.
  String? dest;

  /// Source operands.
  final List<Operand> srcs;

  /// Declared type of `dest`.
  String typeHint;

  /// Whether this instruction may trigger a heap allocation.
  bool mayAlloc;

  /// V8 Ignition-style feedback slot (written by the profiler).
  SlotState? observedSlot;

  /// Legacy two-state type view kept in sync with [observedSlot].
  String? observedType;

  /// Number of times this instruction has been profiled.
  int observationCount;

  /// Instruction index to resume at if a JIT type guard fails.
  int? deoptAnchor;

  /// Inline-cache slot id for this instruction, if it owns one.
  int? icSlot;

  /// Builder: assign an inline-cache slot id to this instruction.
  IIRInstr withIcSlot(int slot) {
    icSlot = slot;
    return this;
  }

  /// Return `true` if this instruction has a concrete (non-dynamic) type hint.
  bool isTyped() => isConcreteType(typeHint);

  /// Return `true` if the profiler has recorded at least one observation.
  bool hasObservation() => observationCount > 0;

  /// Return `true` if multiple types have been observed.
  bool isPolymorphic() => observedType == polymorphicType;

  /// The best available type: concrete hint first, then observed, then `"any"`.
  String effectiveType() {
    if (isTyped()) {
      return typeHint;
    }
    final t = observedType;
    if (t != null && t != polymorphicType) {
      return t;
    }
    return 'any';
  }

  /// Update the observation slot with a new runtime type.
  void recordObservation(String runtimeType) {
    observedSlot ??= SlotState();
    final slot = observedSlot!;
    slot.record(runtimeType);

    // Keep the legacy mirror fields in sync.
    observationCount = slot.count;
    switch (slot.kind) {
      case SlotKind.Monomorphic:
        observedType =
            slot.observations.isEmpty ? null : slot.observations.first;
      case SlotKind.Polymorphic:
      case SlotKind.Megamorphic:
        observedType = polymorphicType;
      // Unreachable: `record` always leaves the slot active (the
      // reference carries the same dead arm).
      // coverage:ignore-start
      case SlotKind.Uninitialized:
        break;
      // coverage:ignore-end
    }
  }

  @override
  String toString() {
    final out = StringBuffer();
    final d = dest;
    if (d != null) {
      out.write('$d = ');
    }
    out.write('$op(');
    for (var i = 0; i < srcs.length; i++) {
      if (i > 0) {
        out.write(', ');
      }
      out.write(_formatOperand(srcs[i]));
    }
    out.write(') : $typeHint');
    if (observationCount > 0) {
      final t = observedType;
      out.write(
          ' [obs=${t == null ? 'None' : 'Some("${debugEscape(t)}")'}×$observationCount]');
    }
    return out.toString();
  }
}
