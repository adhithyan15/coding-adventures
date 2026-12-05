/// Generic pluggable stack-based bytecode execution engine: the
/// fetch-decode-execute machinery (stack, variables, program counter, call
/// stack) with caller-defined opcodes, plus traces, builtins, a typed
/// stack, and context-aware execution.
library;

/// Standard opcode constants (see the reference `opcodes` module).
abstract final class Opcodes {
  static const int loadConst = 0x01;
  static const int pop = 0x02;
  static const int dup = 0x03;
  static const int storeName = 0x04;
  static const int loadName = 0x05;
  static const int storeLocal = 0x06;
  static const int loadLocal = 0x07;
  static const int add = 0x10;
  static const int subtract = 0x11;
  static const int multiply = 0x12;
  static const int divide = 0x13;
  static const int modulo = 0x14;
  static const int equal = 0x20;
  static const int notEqual = 0x21;
  static const int lessThan = 0x22;
  static const int lessEqual = 0x23;
  static const int greaterThan = 0x24;
  static const int greaterEqual = 0x25;
  static const int and = 0x30;
  static const int or = 0x31;
  static const int not = 0x32;
  static const int jump = 0x40;
  static const int jumpIfTrue = 0x41;
  static const int jumpIfFalse = 0x42;
  static const int call = 0x50;
  static const int ret = 0x51;
  static const int print = 0x60;
  static const int halt = 0xFF;
}

/// A single bytecode instruction: an opcode plus an optional operand.
final class Instruction {
  const Instruction({required this.opcode, this.operand});

  final int opcode;
  final Operand? operand;

  @override
  bool operator ==(Object other) =>
      other is Instruction &&
      other.opcode == opcode &&
      other.operand == operand;

  @override
  int get hashCode => Object.hash(opcode, operand);
}

/// An operand: a numeric index or an inline string.
sealed class Operand {
  const Operand();
}

/// A numeric index (into constants, names, locals, or jump targets).
final class IndexOperand extends Operand {
  const IndexOperand(this.index);

  final int index;

  @override
  bool operator ==(Object other) =>
      other is IndexOperand && other.index == index;

  @override
  int get hashCode => index.hashCode;
}

/// A string value used directly.
final class StrOperand extends Operand {
  const StrOperand(this.value);

  final String value;

  @override
  bool operator ==(Object other) => other is StrOperand && other.value == value;

  @override
  int get hashCode => value.hashCode;
}

/// Renders [x] exactly like Rust's `{}` for `f64`: the shortest round-trip
/// digits in plain (never scientific) notation. Dart's `toString` already
/// finds the shortest digits; this only moves the point and spells the
/// specials. (Duplicated from the logic lane to keep this crate dep-free
/// like the reference.)
String _rustFloatDisplay(double x) {
  if (x.isNaN) return 'NaN';
  if (x.isInfinite) return x.isNegative ? '-inf' : 'inf';
  var s = x.toString();
  var sign = '';
  if (s.startsWith('-')) {
    sign = '-';
    s = s.substring(1);
  }
  var mantissa = s;
  var exp = 0;
  final eIndex = s.indexOf('e');
  if (eIndex >= 0) {
    mantissa = s.substring(0, eIndex);
    exp = int.parse(s.substring(eIndex + 1));
  }
  final dot = mantissa.indexOf('.');
  final String digits;
  final int fracLen;
  if (dot >= 0) {
    digits = mantissa.substring(0, dot) + mantissa.substring(dot + 1);
    fracLen = mantissa.length - dot - 1;
  } else {
    digits = mantissa;
    fracLen = 0;
  }
  if (digits.codeUnits.every((c) => c == 0x30)) return '${sign}0';
  final shift = exp - fracLen;
  if (shift >= 0) return '$sign$digits${'0' * shift}';
  final point = digits.length + shift;
  if (point > 0) {
    var frac = digits.substring(point);
    while (frac.endsWith('0')) {
      frac = frac.substring(0, frac.length - 1);
    }
    if (frac.isEmpty) return '$sign${digits.substring(0, point)}';
    return '$sign${digits.substring(0, point)}.$frac';
  }
  return '${sign}0.${'0' * -point}$digits';
}

/// Values that can live on the VM's stack.
sealed class Value {
  const Value();
}

/// A 64-bit signed integer.
final class IntValue extends Value {
  const IntValue(this.value);

  final int value;

  @override
  bool operator ==(Object other) => other is IntValue && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => '$value';
}

/// A 64-bit floating point number.
final class FloatValue extends Value {
  const FloatValue(this.value);

  final double value;

  @override
  bool operator ==(Object other) => other is FloatValue && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => _rustFloatDisplay(value);
}

/// A UTF-8 string.
final class StrValue extends Value {
  const StrValue(this.value);

  final String value;

  @override
  bool operator ==(Object other) => other is StrValue && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => value;
}

/// A boolean value.
final class BoolValue extends Value {
  const BoolValue(this.value);

  final bool value;

  @override
  bool operator ==(Object other) => other is BoolValue && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => '$value';
}

/// A compiled code object (used for functions/closures).
final class CodeValue extends Value {
  const CodeValue(this.code);

  final CodeObject code;

  @override
  bool operator ==(Object other) => other is CodeValue && other.code == code;

  @override
  int get hashCode => code.hashCode;

  @override
  String toString() => '<code>';
}

/// The null value — represents "nothing."
final class NullValue extends Value {
  const NullValue();

  @override
  bool operator ==(Object other) => other is NullValue;

  @override
  int get hashCode => 0x9117;

  @override
  String toString() => 'null';
}

/// A typed VM value: a raw [Value] tagged with an opaque type code.
final class TypedVMValue {
  const TypedVMValue({required this.valueType, required this.value});

  final int valueType;
  final Value value;

  @override
  bool operator ==(Object other) =>
      other is TypedVMValue &&
      other.valueType == valueType &&
      other.value == value;

  @override
  int get hashCode => Object.hash(valueType, value);
}

/// A compiled unit of code: instructions plus constants and names pools.
final class CodeObject {
  CodeObject(
      {required List<Instruction> instructions,
      required List<Value> constants,
      required List<String> names})
      : instructions = List<Instruction>.of(instructions),
        constants = List<Value>.of(constants),
        names = List<String>.of(names);

  final List<Instruction> instructions;
  final List<Value> constants;
  final List<String> names;

  @override
  bool operator ==(Object other) =>
      other is CodeObject &&
      _listsEqual(other.instructions, instructions) &&
      _listsEqual(other.constants, constants) &&
      _listsEqual(other.names, names);

  @override
  int get hashCode => Object.hash(Object.hashAll(instructions),
      Object.hashAll(constants), Object.hashAll(names));
}

bool _listsEqual<T>(List<T> a, List<T> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// An execution trace: a snapshot of VM state at one step.
final class VMTrace {
  const VMTrace(
      {required this.pc,
      required this.instruction,
      required this.stackBefore,
      required this.stackAfter,
      required this.variables,
      required this.output,
      required this.description});

  final int pc;
  final Instruction instruction;
  final List<Value> stackBefore;
  final List<Value> stackAfter;
  final Map<String, Value> variables;
  final String? output;
  final String description;
}

/// Errors that can occur during VM execution. Each carries a message;
/// [toString] renders the exact reference `Display` text.
sealed class VMError implements Exception {
  const VMError(this.message);

  final String message;
}

final class StackUnderflowError extends VMError {
  const StackUnderflowError(super.message);

  @override
  bool operator ==(Object other) =>
      other is StackUnderflowError && other.message == message;

  @override
  int get hashCode => Object.hash(0x57ac, message);

  @override
  String toString() => 'StackUnderflow: $message';
}

final class UndefinedNameError extends VMError {
  const UndefinedNameError(super.message);

  @override
  bool operator ==(Object other) =>
      other is UndefinedNameError && other.message == message;

  @override
  int get hashCode => Object.hash(0xdef1, message);

  @override
  String toString() => 'UndefinedName: $message';
}

final class DivisionByZeroError extends VMError {
  const DivisionByZeroError(super.message);

  @override
  bool operator ==(Object other) =>
      other is DivisionByZeroError && other.message == message;

  @override
  int get hashCode => Object.hash(0xd1b0, message);

  @override
  String toString() => 'DivisionByZero: $message';
}

final class InvalidOpcodeError extends VMError {
  const InvalidOpcodeError(super.message);

  @override
  bool operator ==(Object other) =>
      other is InvalidOpcodeError && other.message == message;

  @override
  int get hashCode => Object.hash(0xbadc, message);

  @override
  String toString() => 'InvalidOpcode: $message';
}

final class InvalidOperandError extends VMError {
  const InvalidOperandError(super.message);

  @override
  bool operator ==(Object other) =>
      other is InvalidOperandError && other.message == message;

  @override
  int get hashCode => Object.hash(0xba9d, message);

  @override
  String toString() => 'InvalidOperand: $message';
}

/// Named `VMTypeError`: plain `TypeError` is taken by `dart:core`.
final class VMTypeError extends VMError {
  const VMTypeError(super.message);

  @override
  bool operator ==(Object other) =>
      other is VMTypeError && other.message == message;

  @override
  int get hashCode => Object.hash(0x7e9, message);

  @override
  String toString() => 'TypeError: $message';
}

final class MaxRecursionError extends VMError {
  const MaxRecursionError(super.message);

  @override
  bool operator ==(Object other) =>
      other is MaxRecursionError && other.message == message;

  @override
  int get hashCode => Object.hash(0xdec9, message);

  @override
  String toString() => 'MaxRecursion: $message';
}

final class GenericVMError extends VMError {
  const GenericVMError(super.message);

  @override
  bool operator ==(Object other) =>
      other is GenericVMError && other.message == message;

  @override
  int get hashCode => Object.hash(0x6e9, message);

  @override
  String toString() => 'Error: $message';
}

/// An opcode handler: executes against [vm] and returns optional output.
/// Throws [VMError] on failure.
typedef OpcodeHandler = String? Function(
    GenericVM vm, Instruction instruction, CodeObject code);

/// A context-aware opcode handler. The context arrives opaque; handlers
/// downcast it (mirroring the reference `Any`).
typedef ContextOpcodeHandler = String? Function(
    GenericVM vm, Instruction instruction, CodeObject code, Object? context);

/// Metadata for a builtin function: a name plus its implementation.
final class BuiltinFunction {
  const BuiltinFunction({required this.name, required this.implementation});

  final String name;
  final Value Function(List<Value> args) implementation;
}

/// A generic, pluggable, stack-based bytecode execution engine.
///
/// The VM owns the fetch-decode-execute machinery; callers define behavior
/// by registering opcode handlers. Public state ([stack], [variables],
/// [locals], [pc], [halted], [output], [callStack], [typedStack],
/// [contextHandlers]) is directly readable for testing and tooling.
final class GenericVM {
  GenericVM()
      : stack = <Value>[],
        variables = <String, Value>{},
        locals = <Value>[],
        pc = 0,
        halted = false,
        output = <String>[],
        callStack = <Map<String, Value>>[],
        typedStack = <TypedVMValue>[],
        contextHandlers = <int, ContextOpcodeHandler>{},
        _handlers = <int, OpcodeHandler>{},
        _builtins = <String, BuiltinFunction>{},
        _maxRecursionDepth = null,
        _frozen = false;

  /// The value stack — the primary operand channel.
  final List<Value> stack;

  /// Named variables (global scope).
  final Map<String, Value> variables;

  /// Local variable slots, indexed by slot number.
  final List<Value> locals;

  /// The program counter: index of the next instruction.
  int pc;

  /// Set by HALT (or a handler); stops the run loop.
  bool halted;

  /// Accumulated PRINT output, in order.
  final List<String> output;

  /// The call stack — saved variable scopes for nested function calls.
  /// Each frame is a snapshot of the variables at the call site.
  final List<Map<String, Value>> callStack;

  /// The typed value stack for parallel-typed execution.
  final List<TypedVMValue> typedStack;

  /// Context-aware opcode handlers, keyed by opcode.
  final Map<int, ContextOpcodeHandler> contextHandlers;

  final Map<int, OpcodeHandler> _handlers;
  final Map<String, BuiltinFunction> _builtins;
  int? _maxRecursionDepth;
  bool _frozen;

  /// Registers a handler, replacing any existing one. Throws a [StateError]
  /// carrying the reference panic text once frozen.
  void registerOpcode(int opcode, OpcodeHandler handler) {
    if (_frozen) {
      throw StateError('Cannot register opcodes on a frozen VM');
    }
    _handlers[opcode] = handler;
  }

  /// Registers a builtin function under [name].
  void registerBuiltin(String name, BuiltinFunction fn) {
    _builtins[name] = fn;
  }

  /// Looks up a builtin function by name, or null when missing.
  BuiltinFunction? getBuiltin(String name) => _builtins[name];

  /// Pushes a value onto the stack.
  void push(Value value) {
    stack.add(value);
  }

  /// Pops the top value, throwing [StackUnderflowError] when empty.
  Value pop() {
    if (stack.isEmpty) {
      throw const StackUnderflowError('Cannot pop from empty stack');
    }
    return stack.removeLast();
  }

  /// Peeks at the top value without removing it.
  Value peek() {
    if (stack.isEmpty) {
      throw const StackUnderflowError('Cannot peek at empty stack');
    }
    return stack.last;
  }

  /// Pushes a frame, enforcing the recursion ceiling when set.
  void pushFrame(Map<String, Value> frame) {
    final max = _maxRecursionDepth;
    if (max != null && callStack.length >= max) {
      throw MaxRecursionError('Maximum recursion depth of $max exceeded');
    }
    callStack.add(frame);
  }

  /// Pops a frame, throwing [GenericVMError] when empty.
  Map<String, Value> popFrame() {
    if (callStack.isEmpty) {
      throw const GenericVMError('Cannot pop from empty call stack');
    }
    return callStack.removeLast();
  }

  /// Advances the program counter by one.
  void advancePc() {
    pc += 1;
  }

  /// Jumps to an absolute instruction index.
  void jumpTo(int target) {
    pc = target;
  }

  /// Merges globals into [variables], overwriting existing keys.
  void injectGlobals(Map<String, Value> globals) {
    for (final entry in globals.entries) {
      variables[entry.key] = entry.value;
    }
  }

  /// Sets the maximum recursion depth (`null` for unlimited).
  void setMaxRecursionDepth(int? depth) {
    _maxRecursionDepth = depth;
  }

  /// The configured recursion ceiling, if any.
  int? get maxRecursionDepth => _maxRecursionDepth;

  /// Freezes (or unfreezes) handler registration.
  void setFrozen(bool frozen) {
    _frozen = frozen;
  }

  /// Whether registration is frozen.
  bool get isFrozen => _frozen;

  /// Executes [code] to completion, returning a trace of every step.
  List<VMTrace> execute(CodeObject code) {
    final traces = <VMTrace>[];
    while (!halted && pc < code.instructions.length) {
      traces.add(step(code));
    }
    return traces;
  }

  /// Executes a single instruction, returning its trace.
  VMTrace step(CodeObject code) {
    final pcBefore = pc;
    final stackBefore = List<Value>.of(stack);
    if (pc < 0 || pc >= code.instructions.length) {
      throw InvalidOpcodeError('PC $pc is out of bounds');
    }
    final instruction = code.instructions[pc];
    final handler = _handlers[instruction.opcode];
    if (handler == null) {
      throw InvalidOpcodeError(
          'No handler for opcode 0x${instruction.opcode.toRadixString(16).toUpperCase().padLeft(2, '0')}');
    }
    final description = handler(this, instruction, code);
    // Auto-advance PC if the handler didn't change it.
    if (pc == pcBefore) {
      pc += 1;
    }
    final stackAfter = List<Value>.of(stack);
    final variables = Map<String, Value>.of(this.variables);
    return VMTrace(
      pc: pcBefore,
      instruction: instruction,
      stackBefore: stackBefore,
      stackAfter: stackAfter,
      variables: variables,
      // The reference computes this through a helper that always yields
      // None, then prefers the description — i.e. exactly `description`.
      output: description,
      description: description ??
          'Executed opcode 0x${instruction.opcode.toRadixString(16).toUpperCase()}',
    );
  }

  /// Resets execution state, preserving handlers and builtins.
  void reset() {
    stack.clear();
    variables.clear();
    locals.clear();
    pc = 0;
    halted = false;
    output.clear();
    callStack.clear();
    typedStack.clear();
  }

  /// Registers a context-aware handler (same frozen rule, with its own
  /// panic text).
  void registerContextOpcode(int opcode, ContextOpcodeHandler handler) {
    if (_frozen) {
      throw StateError('Cannot register context opcodes on a frozen VM');
    }
    contextHandlers[opcode] = handler;
  }

  /// Pushes a typed value onto the typed stack.
  void pushTyped(TypedVMValue value) {
    typedStack.add(value);
  }

  /// Pops a typed value, throwing [StackUnderflowError] when empty.
  TypedVMValue popTyped() {
    if (typedStack.isEmpty) {
      throw const StackUnderflowError('Cannot pop from empty typed stack');
    }
    return typedStack.removeLast();
  }

  /// Peeks at the top typed value without removing it.
  TypedVMValue peekTyped() {
    if (typedStack.isEmpty) {
      throw const StackUnderflowError('Cannot peek at empty typed stack');
    }
    return typedStack.last;
  }

  /// Executes [code] with a context, trying context handlers first and
  /// falling back to regular handlers. Only the regular path auto-advances
  /// the program counter — context handlers manage it themselves.
  void executeWithContext(CodeObject code, Object? context) {
    while (!halted && pc < code.instructions.length) {
      // The while guard already proves pc < instructions.length (the
      // reference's `.get()` None arm for over-long pc is unreachable
      // here, exactly as in the reference loop); only a handler-moved
      // negative pc can fail this check.
      if (pc < 0) {
        throw InvalidOpcodeError('PC $pc is out of bounds');
      }
      final instruction = code.instructions[pc];
      final pcBefore = pc;
      final contextHandler = contextHandlers[instruction.opcode];
      if (contextHandler != null) {
        contextHandler(this, instruction, code, context);
      } else {
        final handler = _handlers[instruction.opcode];
        if (handler == null) {
          throw InvalidOpcodeError(
              'No handler for opcode 0x${instruction.opcode.toRadixString(16).toUpperCase().padLeft(2, '0')}');
        }
        handler(this, instruction, code);
        if (pc == pcBefore) {
          pc += 1;
        }
      }
    }
  }
}
