/// McCarthy 1960 Lisp's own interpreter.
///
/// The Dart lane of the Rust `mccarthy-lisp-vm` crate: executes
/// the [IIRModule] produced by `mccarthy-lisp-iir-compiler`
/// against the dynval-runtime value model and returns a
/// [LispyValue].
library;

import 'package:coding_adventures_dynval_runtime/dynval_runtime.dart';
import 'package:coding_adventures_dynval_runtime/src/builtins.dart' as builtins;
import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart';
import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';

/// Default instruction budget. Far above any real McCarthy
/// program's step count, but a hard backstop against a runaway
/// loop blocking the interpreter forever.
const int defaultInstructionBudget = 10000000;

/// Maximum user-function call-nesting depth. `call` recurses
/// natively (one [_runFunction] frame per active call), so an
/// untrusted `IIRModule` with a self-calling function could
/// otherwise overflow the stack.
const int maxCallDepth = 256;

/// Maximum number of arguments a single `call` may carry. Bounds
/// the up-front argument-vector allocation so a hand-crafted
/// `call` with millions of operands can't OOM before the
/// instruction budget fires.
const int maxCallArgs = 4096;

/// The reserved tag symbol at the head of every closure value
/// `(*CLOSURE* fn-name . env)` the `apply` opcode receives. Must
/// match the same constant in `mccarthy-lisp-iir-compiler`. It is
/// intentionally un-lexable McCarthy source, so a value the VM
/// accepts as a closure can only have been emitted by the
/// compiler — never forged by a user program via `QUOTE`.
const String _closureTag = '*CLOSURE*';

/// A failure while interpreting a McCarthy Lisp [IIRModule].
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
/// (`[-2^60, 2^60 - 1]`). Caught here so it surfaces as a clean
/// error rather than being silently truncated.
final class IntegerOutOfRange extends VmError {
  const IntegerOutOfRange(this.value);

  final int value;

  @override
  bool operator ==(Object other) =>
      other is IntegerOutOfRange && other.value == value;

  @override
  int get hashCode => Object.hash(runtimeType, value);

  @override
  String toString() => "integer literal $value is outside lispy-runtime's "
      'tagged-int range [-2^60, 2^60-1]';
}

/// A `jmp` / `jmp_if_false` targeted a label the function doesn't
/// define.
final class UnknownLabel extends VmError {
  const UnknownLabel(this.name);

  final String name;

  @override
  bool operator ==(Object other) => other is UnknownLabel && other.name == name;

  @override
  int get hashCode => Object.hash(runtimeType, name);

  @override
  String toString() => 'branch to undefined label ${_q(name)}';
}

/// A `call` was made to a function whose parameter count doesn't
/// match the number of arguments supplied.
final class ArityMismatch extends VmError {
  const ArityMismatch(
      {required this.function, required this.expected, required this.got});

  /// The callee's name.
  final String function;

  /// How many parameters it declares.
  final int expected;

  /// How many arguments the `call` supplied.
  final int got;

  @override
  bool operator ==(Object other) =>
      other is ArityMismatch &&
      other.function == function &&
      other.expected == expected &&
      other.got == got;

  @override
  int get hashCode => Object.hash(runtimeType, function, expected, got);

  @override
  String toString() =>
      'function ${_q(function)} expects $expected argument(s), got $got';
}

/// User-function call recursion exceeded [maxCallDepth]. Guards
/// against a stack overflow from a self-calling (or mutually
/// recursive) `IIRModule` on untrusted input.
final class CallDepthExceeded extends VmError {
  const CallDepthExceeded(this.depth);

  final int depth;

  @override
  bool operator ==(Object other) =>
      other is CallDepthExceeded && other.depth == depth;

  @override
  int get hashCode => Object.hash(runtimeType, depth);

  @override
  String toString() =>
      'call depth exceeded $depth \u2014 possible unbounded recursion';
}

/// An `apply` was given a value that is not a closure
/// (`(*CLOSURE* fn-name . env)`). Carries a short description of
/// what was found.
final class NotAClosure extends VmError {
  const NotAClosure(this.what);

  final String what;

  @override
  bool operator ==(Object other) => other is NotAClosure && other.what == what;

  @override
  int get hashCode => Object.hash(runtimeType, what);

  @override
  String toString() => 'cannot apply a non-closure value ($what)';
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
  // The entry point takes no arguments and starts at call depth 0.
  return _runFunction(module, func, const [], _Steps(), budget, 0);
}

/// The register file: register name → live value. A [Map] keeps the
/// VM independent of any register-numbering scheme the compiler
/// uses. Never iterated, so ordering is irrelevant.
typedef _Frame = Map<String, LispyValue>;

/// Shared mutable step counter, threaded through the whole call
/// tree (mirrors the reference's `&mut steps`).
class _Steps {
  int value = 0;
}

LispyValue _runFunction(IIRModule module, IIRFunction func,
    List<LispyValue> args, _Steps steps, int budget, int depth) {
  if (depth > maxCallDepth) {
    throw CallDepthExceeded(maxCallDepth);
  }

  // Bind the arguments to the callee's parameter registers. Arity
  // must match exactly — McCarthy Lisp has no variadics.
  if (args.length != func.params.length) {
    throw ArityMismatch(
        function: func.name, expected: func.params.length, got: args.length);
  }
  final frame = <String, LispyValue>{};
  for (var i = 0; i < args.length; i++) {
    frame[func.params[i].$1] = args[i];
  }
  var pc = 0;

  // Resolve every `label NAME` to its instruction index once, so a
  // jump is an O(1) lookup.
  final labels = _labelTable(func);

  while (pc < func.instructions.length) {
    steps.value += 1;
    if (steps.value > budget) {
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
      case 'mov':
        if (instr.srcs.isEmpty) {
          throw const Malformed('`mov` requires a source operand');
        }
        final value = _readOperand(instr.srcs.first, frame);
        _bindDest(instr, value, frame);
        pc += 1;
      case 'jmp':
        final label = _labelOperand(instr, 0);
        pc = _resolveLabel(labels, label);
      case 'jmp_if_false':
        if (instr.srcs.isEmpty) {
          throw const Malformed(
              '`jmp_if_false` requires srcs[0] (the condition)');
        }
        final cond = _readOperand(instr.srcs.first, frame);
        final label = _labelOperand(instr, 1);
        if (cond.isTruthy()) {
          pc += 1;
        } else {
          pc = _resolveLabel(labels, label);
        }
      case 'call':
        pc = _evalCall(module, instr, frame, steps, budget, depth, pc);
      case 'apply':
        pc = _evalApply(module, instr, frame, steps, budget, depth, pc);
      case 'label':
        pc += 1;
      default:
        throw UnsupportedOp(instr.op);
    }
  }

  throw FellOffEnd(func.name);
}

/// `call FN, args…` — invoke a user function in a fresh frame at
/// depth+1. Returns the next `pc`.
int _evalCall(IIRModule module, IIRInstr instr, _Frame frame, _Steps steps,
    int budget, int depth, int pc) {
  final first = instr.srcs.isEmpty ? null : instr.srcs.first;
  if (first is! OpVar) {
    throw const Malformed('`call` requires srcs[0] = Var(function name)');
  }
  final calleeName = first.name;
  if (instr.srcs.length > maxCallArgs + 1) {
    throw Malformed('`call` has too many arguments (${instr.srcs.length - 1})');
  }
  final callee = module.getFunction(calleeName);
  if (callee == null) {
    throw UnknownFunction(calleeName);
  }
  final callArgs = <LispyValue>[];
  for (final src in instr.srcs.skip(1)) {
    callArgs.add(_readOperand(src, frame));
  }
  final result =
      _runFunction(module, callee, callArgs, steps, budget, depth + 1);
  _bindDest(instr, result, frame);
  return pc + 1;
}

/// `apply CLOSURE, args…` — invoke a closure value, prepending its
/// captured environment to the supplied arguments. Returns the next
/// `pc`.
int _evalApply(IIRModule module, IIRInstr instr, _Frame frame, _Steps steps,
    int budget, int depth, int pc) {
  if (instr.srcs.isEmpty) {
    throw const Malformed('`apply` requires srcs[0] (the closure register)');
  }
  final closure = _readOperand(instr.srcs.first, frame);
  final destructured = _destructureClosure(closure);
  final calleeName = destructured.$1;
  final env = destructured.$2;
  if (instr.srcs.length > maxCallArgs + 1) {
    throw Malformed(
        '`apply` has too many arguments (${instr.srcs.length - 1})');
  }
  final callee = module.getFunction(calleeName);
  if (callee == null) {
    throw UnknownFunction(calleeName);
  }
  final callArgs = _flattenEnv(env);
  for (final src in instr.srcs.skip(1)) {
    callArgs.add(_readOperand(src, frame));
  }
  final result =
      _runFunction(module, callee, callArgs, steps, budget, depth + 1);
  _bindDest(instr, result, frame);
  return pc + 1;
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
/// The operand encodings match what `mccarthy-lisp-iir-compiler`
/// emits:
///
/// - `Int(0)` with `type_hint == "ref<LispyPair>"` → the **nil**
///   sentinel.
/// - any other `Int(n)` → a tagged integer.
/// - `Var(name)` → an **interned symbol** (not a register read).
/// - `Bool(b)` → `#t` / `#f`.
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
    OpBool(:final value) => LispyValue.fromBool(value),
    OpVar(:final name) => LispyValue.symbol(intern(name)),
    OpFloat() => throw const Malformed(
        'McCarthy Lisp 1.0 has no floats; unexpected Float operand in `const`'),
    // LANG83 PR5b: a raw-byte string literal is `str_const`'s alone.
    OpBytes() => throw const Malformed('unexpected raw-byte literal operand'),
    OpStr() => throw const Malformed(
        'unexpected Str operand in `const` (symbols use Var, not Str)'),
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

/// Map a McCarthy builtin name to its `dynval-runtime`
/// implementation: exactly the data primitives + predicates the
/// compiler emits.
BuiltinFn<LispyValue>? _resolveBuiltin(String name) {
  switch (name) {
    case 'cons':
      return builtins.cons;
    case 'car':
      return builtins.car;
    case 'cdr':
      return builtins.cdr;
    case 'pair?':
      return builtins.pairP;
    case 'not':
      return builtins.not;
    case 'equal?':
      return builtins.equalP;
    default:
      return null;
  }
}

/// Map each `label NAME` instruction to its index in the function
/// body.
Map<String, int> _labelTable(IIRFunction func) {
  final labels = <String, int>{};
  for (var i = 0; i < func.instructions.length; i++) {
    final instr = func.instructions[i];
    if (instr.op == 'label' &&
        instr.srcs.isNotEmpty &&
        instr.srcs.first is OpVar) {
      labels[(instr.srcs.first as OpVar).name] = i;
    }
  }
  return labels;
}

/// Read the label-name operand at [idx] from a branch instruction.
String _labelOperand(IIRInstr instr, int idx) {
  final src = idx < instr.srcs.length ? instr.srcs[idx] : null;
  if (src is! OpVar) {
    throw Malformed(
        '`${instr.op}` requires a label name (a Var) at srcs[$idx]');
  }
  return src.name;
}

/// Resolve a label name to its instruction index.
int _resolveLabel(Map<String, int> labels, String name) {
  final pc = labels[name];
  if (pc == null) {
    throw UnknownLabel(name);
  }
  return pc;
}

/// Destructure a closure value `(*CLOSURE* fn-name . env)` into its
/// callee function name and captured environment.
(String, LispyValue) _destructureClosure(LispyValue v) {
  late final LispyValue head;
  try {
    head = builtins.car([v]);
  } on RuntimeError {
    throw const NotAClosure('not a pair');
  }
  if (head.asSymbol() != intern(_closureTag)) {
    throw const NotAClosure('a pair, but not a closure (wrong tag)');
  }
  // `car` just succeeded, so `v` is a pair and this `cdr` cannot
  // fail (`cdr` fails only on non-pairs, single-threaded with no
  // mutation between). The reference maps the impossible failure
  // to 'malformed closure'; the mapping is dead here.
  final rest = builtins.cdr([v]);
  late final LispyValue fnSym;
  try {
    fnSym = builtins.car([rest]);
  } on RuntimeError {
    throw const NotAClosure('closure missing its function name');
  }
  // Same proof as above: `rest` is a pair, so this `cdr` cannot
  // fail (the reference's 'closure missing its environment').
  final env = builtins.cdr([rest]);
  final id = fnSym.asSymbol();
  if (id == null) {
    throw const NotAClosure('closure function slot is not a symbol');
  }
  // The intern table only grows (no removal API), and a live
  // symbol's id necessarily came from `intern`, so `nameOf` cannot
  // return null here (the reference's 'un-interned function').
  final name = nameOf(id)!;
  return (name, env);
}

/// Flatten a closure environment `(v1 v2 … vk)` into a list, in
/// order. The length is capped at [maxCallArgs] so a hand-crafted
/// module can't make `apply` allocate without bound.
List<LispyValue> _flattenEnv(LispyValue env) {
  final out = <LispyValue>[];
  var cur = env;
  while (!cur.isNil()) {
    if (out.length >= maxCallArgs) {
      throw const Malformed('closure environment is too large');
    }
    late final LispyValue v;
    try {
      v = builtins.car([cur]);
    } on RuntimeError {
      throw const NotAClosure('closure env is not a proper list');
    }
    out.add(v);
    // `car` just succeeded, so `cur` is a pair and this `cdr`
    // cannot fail (same proof as `_destructureClosure`).
    cur = builtins.cdr([cur]);
  }
  return out;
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
/// an `Int` / `Bool` is an immediate. (`const` handles its `Var`
/// specially — see [_evalConst].)
LispyValue _readOperand(Operand op, _Frame frame) {
  return switch (op) {
    OpVar(:final name) => frame[name] ?? (throw UndefinedRegister(name)),
    OpInt(:final value) => _dynInt(value),
    OpBool(:final value) => LispyValue.fromBool(value),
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
