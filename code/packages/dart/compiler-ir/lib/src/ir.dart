import 'constants.dart';
import 'errors.dart';
import 'opcodes.dart';

bool _listEquals<T>(List<T> a, List<T> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

/// Closed sealed operand domain for BF03 core-text-v1 instructions.
sealed class IrOperand {
  const IrOperand();

  /// Canonical text spelling of this operand.
  String render();
}

/// Virtual register operand (`vN`, where `0 <= N <= 65535`).
final class IrRegister extends IrOperand {
  const IrRegister(this.index);

  /// Non-negative register index.
  final int index;

  @override
  String render() => '$registerPrefix$index';

  @override
  bool operator ==(Object other) =>
      identical(this, other) || other is IrRegister && other.index == index;

  @override
  int get hashCode => Object.hash(IrRegister, index);

  @override
  String toString() => render();
}

/// Signed 32-bit immediate operand (`-2147483648..2147483647`).
final class IrImmediate extends IrOperand {
  const IrImmediate(this.value);

  /// Immediate integer value.
  final int value;

  @override
  String render() => value.toString();

  @override
  bool operator ==(Object other) =>
      identical(this, other) || other is IrImmediate && other.value == value;

  @override
  int get hashCode => Object.hash(IrImmediate, value);

  @override
  String toString() => render();
}

/// ASCII identifier label operand.
final class IrLabel extends IrOperand {
  const IrLabel(this.name);

  /// Label identifier name.
  final String name;

  @override
  String render() => name;

  @override
  bool operator ==(Object other) =>
      identical(this, other) || other is IrLabel && other.name == name;

  @override
  int get hashCode => Object.hash(IrLabel, name);

  @override
  String toString() => render();
}

/// Inert printable-ASCII COMMENT payload operand (never an execution label).
final class IrText extends IrOperand {
  const IrText(this.value);

  /// Comment text value.
  final String value;

  @override
  String render() => value;

  @override
  bool operator ==(Object other) =>
      identical(this, other) || other is IrText && other.value == value;

  @override
  int get hashCode => Object.hash(IrText, value);

  @override
  String toString() => render();
}

/// Immutable `.data` declaration record (`{label, size, init}`).
final class IrDataDecl {
  const IrDataDecl({
    required this.label,
    required this.size,
    required this.init,
  });

  final String label;
  final int size;
  final int init;

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is IrDataDecl &&
          other.label == label &&
          other.size == size &&
          other.init == init;

  @override
  int get hashCode => Object.hash(label, size, init);
}

/// Immutable IR instruction record (`{op, operands, id}`).
final class IrInstruction {
  IrInstruction({
    required this.op,
    List<IrOperand> operands = const <IrOperand>[],
    required this.id,
  }) : operands = List<IrOperand>.unmodifiable(operands);

  final IrOp op;
  final List<IrOperand> operands;
  final int id;

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is IrInstruction &&
          other.op == op &&
          other.id == id &&
          _listEquals(other.operands, operands);

  @override
  int get hashCode => Object.hash(op, id, Object.hashAll(operands));
}

/// Immutable BF03 core-text-v1 IR program (`{version, entry, data, instructions}`).
final class IrProgram {
  IrProgram({
    this.version = expectedIrVersion,
    required this.entryLabel,
    List<IrDataDecl> data = const <IrDataDecl>[],
    List<IrInstruction> instructions = const <IrInstruction>[],
  })  : data = List<IrDataDecl>.unmodifiable(data),
        instructions = List<IrInstruction>.unmodifiable(instructions);

  final int version;
  final String entryLabel;
  final List<IrDataDecl> data;
  final List<IrInstruction> instructions;

  /// Returns a new [IrProgram] with [decl] appended to [data].
  IrProgram addingData(IrDataDecl decl) => IrProgram(
        version: version,
        entryLabel: entryLabel,
        data: <IrDataDecl>[...data, decl],
        instructions: instructions,
      );

  /// Returns a new [IrProgram] with [instruction] appended to [instructions].
  IrProgram addingInstruction(IrInstruction instruction) => IrProgram(
        version: version,
        entryLabel: entryLabel,
        data: data,
        instructions: <IrInstruction>[...instructions, instruction],
      );

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is IrProgram &&
          other.version == version &&
          other.entryLabel == entryLabel &&
          _listEquals(other.data, data) &&
          _listEquals(other.instructions, instructions);

  @override
  int get hashCode => Object.hash(
        version,
        entryLabel,
        Object.hashAll(data),
        Object.hashAll(instructions),
      );
}

/// Computes a bounded, atomic ordinary-ID suffix allocation.
///
/// Validates `start in 0..2147483647`, `count in 0..256`, and
/// `count <= 2147483648 - start` before allocating.
({List<int> values, int next}) coreIdSequence(int start, int count) {
  if (start < minOrdinaryId ||
      start > maxOrdinaryId ||
      count < minIdSequenceCount ||
      count > maxIdSequenceCount ||
      count > exhaustedNextId - start) {
    throw const CompilerIrException.invalidIdSequence();
  }
  final values = List<int>.unmodifiable(
    List<int>.generate(count, (i) => start + i, growable: false),
  );
  return (values: values, next: start + count);
}

/// Monotonic ordinary-ID generator with atomic exhaustion rejection.
final class IdGenerator {
  IdGenerator([int start = minOrdinaryId]) : _next = start {
    if (start < minOrdinaryId || start > exhaustedNextId) {
      throw const CompilerIrException.invalidIdSequence();
    }
  }

  int _next;

  /// Next counter value (may equal [exhaustedNextId] after allocating the last ID).
  int get current => _next;

  /// Allocates and returns the next ordinary instruction ID.
  ///
  /// Throws [CompilerIrException.invalidIdSequence] atomically if exhausted.
  int next() {
    if (_next > maxOrdinaryId) {
      throw const CompilerIrException.invalidIdSequence();
    }
    final allocated = _next;
    _next += 1;
    return allocated;
  }
}
