import 'constants.dart';
import 'errors.dart';

bool isValidUtf16Text(String value, int maxLength) {
  if (value.isEmpty || value.length > maxLength) return false;
  var index = 0;
  while (index < value.length) {
    final unit = value.codeUnitAt(index);
    if (unit == charNul) return false;
    if (unit >= highSurrogateStart && unit <= highSurrogateEnd) {
      if (index + 1 >= value.length) return false;
      final next = value.codeUnitAt(index + 1);
      if (next < lowSurrogateStart || next > lowSurrogateEnd) return false;
      index += 2;
      continue;
    }
    if (unit >= lowSurrogateStart && unit <= lowSurrogateEnd) return false;
    index += 1;
  }
  return true;
}

void validateIdentifier(int value) {
  if (value < minNonNegative || value > maxSafeInt32) {
    throw const CompilerSourceMapException.invalidIdentifier();
  }
}

void validateSpanValue(int value) {
  if (value < minNonNegative || value > maxSafeInt32) {
    throw const CompilerSourceMapException.invalidSpan();
  }
}

void validateSpanRange(int mcOffset, int mcLength) {
  validateSpanValue(mcOffset);
  validateSpanValue(mcLength);
  if (mcOffset > maxSafeInt32 - mcLength) {
    throw const CompilerSourceMapException.invalidSpan();
  }
}

final class SourcePosition {
  factory SourcePosition({
    required String file,
    required int line,
    required int column,
    required int length,
  }) {
    if (!isValidUtf16Text(file, maxFileLength) ||
        line < minLineOrColumn ||
        line > maxSafeInt32 ||
        column < minLineOrColumn ||
        column > maxSafeInt32 ||
        length < minNonNegative ||
        length > maxSafeInt32) {
      throw const CompilerSourceMapException.invalidPosition();
    }
    return SourcePosition._(file, line, column, length);
  }

  const SourcePosition._(this.file, this.line, this.column, this.length);

  final String file;
  final int line;
  final int column;
  final int length;

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is SourcePosition &&
          file == other.file &&
          line == other.line &&
          column == other.column &&
          length == other.length;

  @override
  int get hashCode => Object.hash(file, line, column, length);

  @override
  String toString() => '$file:$line:$column (len=$length)';
}

final class SourceToAstEntry {
  const SourceToAstEntry({required this.pos, required this.astNodeId});

  final SourcePosition pos;
  final int astNodeId;
}

final class AstToIrEntry {
  const AstToIrEntry({required this.astNodeId, required this.irIds});

  final int astNodeId;
  final List<int> irIds;
}

final class IrToIrEntry {
  const IrToIrEntry({required this.originalId, required this.newIds});

  final int originalId;
  final List<int> newIds;
}

final class IrToMachineCodeSpan {
  const IrToMachineCodeSpan({required this.mcOffset, required this.mcLength});

  final int mcOffset;
  final int mcLength;

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is IrToMachineCodeSpan &&
          mcOffset == other.mcOffset &&
          mcLength == other.mcLength;

  @override
  int get hashCode => Object.hash(mcOffset, mcLength);
}

final class IrToMachineCodeEntry {
  const IrToMachineCodeEntry({
    required this.irId,
    required this.mcOffset,
    required this.mcLength,
  });

  final int irId;
  final int mcOffset;
  final int mcLength;

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is IrToMachineCodeEntry &&
          irId == other.irId &&
          mcOffset == other.mcOffset &&
          mcLength == other.mcLength;

  @override
  int get hashCode => Object.hash(irId, mcOffset, mcLength);
}
