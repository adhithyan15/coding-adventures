/// Macsyma's own v0 interpreter.
///
/// The Dart lane of the Rust `macsyma-vm` crate: executes the
/// [IIRModule] produced by `macsyma-iir-compiler` against the
/// dynval-runtime value model and returns a [LispyValue].
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';

/// Default instruction budget. Far above any real v0 program's step
/// count (v0 has no loops), but a hard backstop nonetheless.
const int defaultInstructionBudget = 10000000;

/// A failure while interpreting a Macsyma [IIRModule].
///
/// Thrown (rather than returned) following the lane convention for
/// the reference's `Result<_, VmError>`.
sealed class VmError implements Exception {
  const VmError();
}

/// The module has no `entry_point` set.
final class NoEntryPoint extends VmError {
  const NoEntryPoint();

  @override
  bool operator ==(Object other) => other is NoEntryPoint;

  @override
  int get hashCode => runtimeType.hashCode;

  @override
  String toString() => 'module has no entry_point';
}

/// `entry_point` names a function the module does not contain.
final class UnknownFunction extends VmError {
  const UnknownFunction(this.name);

  final String name;

  @override
  bool operator ==(Object other) =>
      other is UnknownFunction && other.name == name;

  @override
  int get hashCode => Object.hash(runtimeType, name);

  @override
  String toString() => 'unknown function ${_q(name)}';
}

/// Control reached the end of a function without a `ret`.
final class FellOffEnd extends VmError {
  const FellOffEnd(this.name);

  final String name;

  @override
  bool operator ==(Object other) => other is FellOffEnd && other.name == name;

  @override
  int get hashCode => Object.hash(runtimeType, name);

  @override
  String toString() => 'function ${_q(name)} ran off the end without `ret`';
}

/// An instruction this VM doesn't execute (v0 has no branches,
/// calls, or closures). Carries the opcode.
final class UnsupportedOp extends VmError {
  const UnsupportedOp(this.op);

  final String op;

  @override
  bool operator ==(Object other) => other is UnsupportedOp && other.op == op;

  @override
  int get hashCode => Object.hash(runtimeType, op);

  @override
  String toString() => 'unsupported opcode ${_q(op)}';
}

/// An instruction was missing a `dest`, an operand, etc.
final class Malformed extends VmError {
  const Malformed(this.message);

  final String message;

  @override
  bool operator ==(Object other) =>
      other is Malformed && other.message == message;

  @override
  int get hashCode => Object.hash(runtimeType, message);

  @override
  String toString() => 'malformed instruction: $message';
}

/// A register was read before it was written.
final class UndefinedRegister extends VmError {
  const UndefinedRegister(this.name);

  final String name;

  @override
  bool operator ==(Object other) =>
      other is UndefinedRegister && other.name == name;

  @override
  int get hashCode => Object.hash(runtimeType, name);

  @override
  String toString() => 'register ${_q(name)} read before written';
}

/// A `call_builtin` named a builtin `dynval-runtime` doesn't provide.
final class UnknownBuiltin extends VmError {
  const UnknownBuiltin(this.name);

  final String name;

  @override
  bool operator ==(Object other) =>
      other is UnknownBuiltin && other.name == name;

  @override
  int get hashCode => Object.hash(runtimeType, name);

  @override
  String toString() => 'unknown builtin ${_q(name)}';
}

/// A `dynval-runtime` builtin raised a runtime trap (wrong arity,
/// type error, division by zero, overflow, …). Carries its message.
final class Runtime extends VmError {
  const Runtime(this.message);

  final String message;

  @override
  bool operator ==(Object other) =>
      other is Runtime && other.message == message;

  @override
  int get hashCode => Object.hash(runtimeType, message);

  @override
  String toString() => 'runtime error: $message';
}

/// The per-run instruction budget was exhausted.
final class InstructionBudgetExceeded extends VmError {
  const InstructionBudgetExceeded(this.budget);

  final int budget;

  @override
  bool operator ==(Object other) =>
      other is InstructionBudgetExceeded && other.budget == budget;

  @override
  int get hashCode => Object.hash(runtimeType, budget);

  @override
  String toString() => 'instruction budget ($budget) exceeded '
      '\u2014 possible infinite loop';
}

/// An integer literal outside `dynval-runtime`'s tagged-int range
/// (`[-2^60, 2^60 - 1]`). A known v0 gap tied to Wave 2 (bignum
/// support) — see `macsyma-iir-vm.md` §6.
final class IntegerOutOfRange extends VmError {
  const IntegerOutOfRange(this.value);

  final int value;

  @override
  bool operator ==(Object other) =>
      other is IntegerOutOfRange && other.value == value;

  @override
  int get hashCode => Object.hash(runtimeType, value);

  @override
  String toString() => "integer literal $value is outside dynval-runtime's "
      'tagged-int range [-2^60, 2^60-1]';
}

/// Execute [module]'s entry-point function and return its result.
///
/// Throws a [VmError] on any failure: missing entry point,
/// unsupported opcode, builtin trap, etc.
LispyValue run(IIRModule module) =>
    runWithBudget(module, defaultInstructionBudget);

/// Like [run], but with an explicit instruction budget (the maximum
/// number of instructions executed before
/// [InstructionBudgetExceeded]).
///
/// Throws a [VmError] on any failure. The budget's domain is
/// non-negative integers (the reference's `u64`).
LispyValue runWithBudget(IIRModule module, int budget) {
  final entry = module.entryPoint;
  if (entry == null) {
    throw const NoEntryPoint();
  }
  final func = module.getFunction(entry);
  if (func == null) {
    throw UnknownFunction(entry);
  }
  return _runFunction(func, budget);
}

/// The register file: register name → live value. A [Map] keeps the
/// VM independent of any register-numbering scheme the compiler
/// uses. Never iterated, so ordering is irrelevant.
typedef _Frame = Map<String, LispyValue>;

LispyValue _runFunction(IIRFunction func, int budget) {
  final frame = <String, LispyValue>{};
  var pc = 0;
  var count = 0;

  while (pc < func.instructions.length) {
    count += 1;
    if (count > budget) {
      throw InstructionBudgetExceeded(budget);
    }

    final instr = func.instructions[pc];
    switch (instr.op) {
      case 'const':
        final value = _evalConst(instr);
        _bindDest(instr, value, frame);
        pc += 1;
      case 'call_builtin':
        final value = _evalCallBuiltin(instr, frame);
        _bindDest(instr, value, frame);
        pc += 1;
      case 'ret':
        if (instr.srcs.isEmpty) {
          throw const Malformed('`ret` requires a source operand');
        }
        return _readOperand(instr.srcs.first, frame);
      default:
        throw UnsupportedOp(instr.op);
    }
  }

  throw FellOffEnd(func.name);
}

/// Store an instruction's result in its `dest` register.
void _bindDest(IIRInstr instr, LispyValue value, _Frame frame) {
  final dest = instr.dest;
  if (dest == null) {
    throw Malformed('`${instr.op}` requires a dest register');
  }
  frame[dest] = value;
}

/// Materialise a `const` instruction's literal into a [LispyValue].
///
/// The operand encodings match what `macsyma-iir-compiler` emits (the
/// same conventions established across this rollout's other
/// frontends).
LispyValue _evalConst(IIRInstr instr) {
  if (instr.srcs.isEmpty) {
    throw const Malformed('`const` requires a source operand');
  }
  final src = instr.srcs.first;
  if (src is OpInt && src.value == 0 && instr.typeHint == 'ref<LispyPair>') {
    return LispyValue.nil;
  }
  return switch (src) {
    OpInt(:final value) => _dynInt(value),
    OpVar(:final name) => LispyValue.symbol(intern(name)),
    OpBool() => throw const Malformed('Macsyma v0 has no boolean literals; '
        'unexpected Bool operand in `const`'),
    OpFloat() => throw const Malformed(
        'Macsyma v0 has no floats (macsyma-iir-vm.md \u00a73); '
        'unexpected Float operand in `const`'),
    // LANG83 PR5b: a raw-byte string literal is `str_const`'s alone.
    OpBytes() => throw const Malformed('unexpected raw-byte literal operand'),
    OpStr() => throw const Malformed('Macsyma v0 has no string literals; '
        'unexpected Str operand in `const`'),
  };
}

/// Execute a `call_builtin`: `srcs[0]` is the builtin's name (a
/// `Var`), the remaining sources are argument registers.
LispyValue _evalCallBuiltin(IIRInstr instr, _Frame frame) {
  if (instr.srcs.isEmpty || instr.srcs.first is! OpVar) {
    throw const Malformed('`call_builtin` requires srcs[0] to be the '
        'builtin name (a Var)');
  }
  final name = (instr.srcs.first as OpVar).name;

  final args = <LispyValue>[];
  for (final src in instr.srcs.skip(1)) {
    args.add(_readOperand(src, frame));
  }

  final builtin = _resolveBuiltin(name);
  if (builtin == null) {
    throw UnknownBuiltin(name);
  }
  try {
    return builtin(args);
  } on RuntimeError catch (e) {
    throw Runtime(e.toString());
  }
}

/// Map a Macsyma v0 builtin name to its `dynval-runtime`
/// implementation.
///
/// `car`/`cdr` are wired even though v0's own lowering never emits
/// them — free to include, and useful for hand-built test modules
/// that inspect a result.
BuiltinFn<LispyValue>? _resolveBuiltin(String name) {
  switch (name) {
    case '+':
      return builtins.add;
    case '-':
      return builtins.sub;
    case '*':
      return builtins.mul;
    case '/':
      return builtins.div;
    case 'cons':
      return builtins.cons;
    case 'car':
      return builtins.car;
    case 'cdr':
      return builtins.cdr;
    default:
      return null;
  }
}

/// Build a tagged integer, rejecting values outside
/// `dynval-runtime`'s 61-bit tagged-int range rather than letting
/// [LispyValue.fromInt] silently wrap them in release builds.
LispyValue _dynInt(int n) {
  if (n >= minImmediateInt && n <= maxImmediateInt) {
    return LispyValue.fromInt(n);
  }
  throw IntegerOutOfRange(n);
}

/// Read an operand in *value* position: a `Var` is a register read;
/// an `Int` is an immediate. (`const` handles its `Var`
/// specially — see [_evalConst].)
LispyValue _readOperand(Operand op, _Frame frame) {
  return switch (op) {
    OpVar(:final name) => frame[name] ?? (throw UndefinedRegister(name)),
    OpInt(:final value) => _dynInt(value),
    OpBool() => throw const Malformed('unexpected Bool operand'),
    OpFloat() => throw const Malformed('unexpected Float operand'),
    // LANG83 PR5b: a raw-byte string literal is `str_const`'s alone.
    OpBytes() => throw const Malformed('unexpected raw-byte literal operand'),
    OpStr() => throw const Malformed('unexpected Str operand'),
  };
}

/// Quote [s] like Rust's `{:?}` Debug format for strings.
String _q(String s) => '"${_debugEscape(s)}"';

/// Escape [s] like Rust's `{:?}` Debug format for strings.
///
/// Short forms (`\"`, `\\`, `\n`, `\r`, `\t`, `\0`), then
/// `\u{hex}` for every other non-printable scalar: C0, DEL, C1,
/// spaces other than U+0020, line/paragraph separators, format
/// controls, private use, and noncharacters. Table verified
/// scalar-by-scalar against `rustc` (see the edge tests and the
/// differential's hex-name alphabet).
///
/// Known boundary: unassigned (Cn) scalars print raw here while
/// Rust escapes them — matching that needs Rust's exact Unicode
/// tables. No valid IIR names contain them.
String _debugEscape(String s) {
  final out = StringBuffer();
  for (final rune in s.runes) {
    if (rune == 0x22) {
      out.write('\\"');
    } else if (rune == 0x5C) {
      out.write('\\\\');
    } else if (rune == 0x0A) {
      out.write('\\n');
    } else if (rune == 0x0D) {
      out.write('\\r');
    } else if (rune == 0x09) {
      out.write('\\t');
    } else if (rune == 0x00) {
      out.write('\\0');
    } else if (rune < 0x20 ||
        (rune >= 0x7F && rune <= 0x9F) ||
        _isUnprintable(rune)) {
      out.write('\\u{${rune.toRadixString(16)}}');
    } else {
      out.writeCharCode(rune);
    }
  }
  return out.toString();
}

/// Non-printable scalars above U+009F, as inclusive ranges: Zs
/// sans space, Zl, Zp, Cf, Co, and FDD0–FDEF (noncharacters
/// U+nFFFE/F are handled by the trailing rule).
bool _isUnprintable(int r) {
  const ranges = [
    (0xA0, 0xA0),
    (0x1680, 0x1680),
    (0x2000, 0x200A),
    (0x2028, 0x2029),
    (0x202F, 0x202F),
    (0x205F, 0x205F),
    (0x3000, 0x3000),
    (0xAD, 0xAD),
    (0x600, 0x605),
    (0x61C, 0x61C),
    (0x6DD, 0x6DD),
    (0x70F, 0x70F),
    (0x890, 0x891),
    (0x8E2, 0x8E2),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x13438),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
    (0xE0100, 0xE01EF),
    (0xE000, 0xF8FF),
    (0xF0000, 0xFFFFD),
    (0x100000, 0x10FFFD),
    (0xFDD0, 0xFDEF),
  ];
  for (final range in ranges) {
    if (r >= range.$1 && r <= range.$2) {
      return true;
    }
  }
  return (r & 0xFFFF) >= 0xFFFE;
}
