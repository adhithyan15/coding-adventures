/// Deopt protocol: frame descriptors and native locations.
///
/// The Dart lane of the reference `deopt` module: per-anchor
/// metadata for materialising interpreter frames from native
/// frames when guards fail.
library;

import 'value.dart';

/// Where in the native frame a single live value resides at a
/// deopt anchor.
sealed class NativeLocation {
  const NativeLocation();
}

/// Hardware register by the codegen's numbering (u8 domain).
final class Register extends NativeLocation {
  /// Create the location.
  const Register(this.index);

  /// The register index.
  final int index;

  @override
  bool operator ==(Object other) => other is Register && other.index == index;

  @override
  int get hashCode => Object.hash(runtimeType, index);
}

/// Byte offset from the frame pointer (i32 domain; negative is
/// below FP on System V).
final class StackSlot extends NativeLocation {
  /// Create the location.
  const StackSlot(this.offset);

  /// The byte offset.
  final int offset;

  @override
  bool operator ==(Object other) =>
      other is StackSlot && other.offset == offset;

  @override
  int get hashCode => Object.hash(runtimeType, offset);
}

/// Compile-time-known constant used directly (u64 domain).
final class Constant extends NativeLocation {
  /// Create the location.
  const Constant(this.value);

  /// The constant word.
  final int value;

  @override
  bool operator ==(Object other) => other is Constant && other.value == value;

  @override
  int get hashCode => Object.hash(runtimeType, value);
}

/// One IIR variable's deopt metadata.
class RegisterEntry {
  /// Create an entry.
  RegisterEntry({
    required this.irName,
    required this.location,
    required this.repr,
    this.speculatedTypeTag,
  });

  /// IIR variable name (matches an `IIRInstr::dest`).
  final String irName;

  /// Where the value lives in the native frame.
  final NativeLocation location;

  /// How the value is encoded.
  final BoxedReprToken repr;

  /// The speculated type tag (defensive-deopt hint). Mutable like
  /// the reference's `pub` field.
  int? speculatedTypeTag;

  @override
  bool operator ==(Object other) =>
      other is RegisterEntry &&
      other.irName == irName &&
      other.location == location &&
      other.repr == repr &&
      other.speculatedTypeTag == speculatedTypeTag;

  @override
  int get hashCode => Object.hash(irName, location, repr, speculatedTypeTag);
}

/// Per-deopt-anchor metadata for reconstructing an interpreter frame.
class FrameDescriptor {
  /// Construct a descriptor with no registers — a placeholder the
  /// codegen fills in via [withRegister].
  FrameDescriptor(this.irIndex) : registers = [];

  /// Construct with an explicit register list.
  FrameDescriptor.withRegisters(
      {required this.irIndex, required List<RegisterEntry> registers})
      : registers = List.of(registers);

  /// IIR instruction index to resume the interpreter at.
  final int irIndex;

  /// One entry per live IIR variable (order insignificant).
  final List<RegisterEntry> registers;

  /// Append a register entry; chains for fluent construction.
  FrameDescriptor withRegister(RegisterEntry entry) {
    registers.add(entry);
    return this;
  }

  @override
  bool operator ==(Object other) =>
      other is FrameDescriptor &&
      other.irIndex == irIndex &&
      _entriesEqual(other.registers, registers);

  @override
  int get hashCode => Object.hash(irIndex, Object.hashAll(registers));
}

bool _entriesEqual(List<RegisterEntry> a, List<RegisterEntry> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// Deopt metadata for an inlined-call site: one [FrameDescriptor]
/// per inlined level, caller→callee order.
class InlinedDeoptDescriptor {
  /// Create a descriptor.
  InlinedDeoptDescriptor({required List<FrameDescriptor> frames})
      : frames = List.of(frames);

  /// Construct a descriptor for a non-inlined deopt point — a
  /// single frame.
  factory InlinedDeoptDescriptor.single(FrameDescriptor frame) =>
      InlinedDeoptDescriptor(frames: [frame]);

  /// Inlined frames in caller→callee order.
  final List<FrameDescriptor> frames;

  /// True iff this descriptor describes inlined frames (more than
  /// one level).
  bool isInlined() => frames.length > 1;

  @override
  bool operator ==(Object other) =>
      other is InlinedDeoptDescriptor && _framesEqual(other.frames, frames);

  @override
  int get hashCode => Object.hashAll(frames);
}

bool _framesEqual(List<FrameDescriptor> a, List<FrameDescriptor> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// Compile-time-assigned id for a deopt anchor.
class DeoptAnchor implements Comparable<DeoptAnchor> {
  /// Create an id from its raw value.
  const DeoptAnchor(this.value);

  /// The raw id.
  final int value;

  @override
  int compareTo(DeoptAnchor other) => value.compareTo(other.value);

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator <(DeoptAnchor other) => value < other.value;

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator <=(DeoptAnchor other) => value <= other.value;

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator >(DeoptAnchor other) => value > other.value;

  /// Ordering by raw value, mirroring the derived `Ord`.
  bool operator >=(DeoptAnchor other) => value >= other.value;

  @override
  bool operator ==(Object other) =>
      other is DeoptAnchor && other.value == value;

  @override
  int get hashCode => value.hashCode;

  @override
  String toString() => 'anchor#$value';
}
