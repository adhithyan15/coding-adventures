/// `SourceLoc` — one source position attached to one IIR instruction.
///
/// The Dart lane of the reference `source_loc` module.
library;

/// One source position attached to one IIR instruction.
///
/// Coordinates are 1-based. The sentinel [SourceLoc.synthetic]
/// (line `0`, column `0`) marks instructions with no real source
/// counterpart.
class SourceLoc {
  /// Build a `SourceLoc`, clamping oversize values to 0xFFFFFFFF.
  ///
  /// Values larger than `u32::MAX` are clamped — a 4-billion-line
  /// source file is not a real-world input, and saturating is safer
  /// than wrapping. Negative values (unrepresentable in the
  /// reference's `usize`) clamp to 0.
  SourceLoc(int line, int column)
      : line = line.clamp(0, 0xFFFFFFFF),
        column = column.clamp(0, 0xFFFFFFFF);

  const SourceLoc._(this.line, this.column);

  /// Sentinel for instructions synthesised by the compiler with no
  /// real source counterpart.
  static const SourceLoc synthetic = SourceLoc._(0, 0);

  /// 1-based line number. `0` means synthetic (with column `0`).
  final int line;

  /// 1-based column number. `0` means synthetic (with line `0`).
  final int column;

  /// Is this the synthetic-instruction sentinel?
  bool isSynthetic() => line == 0 && column == 0;

  @override
  bool operator ==(Object other) =>
      other is SourceLoc && other.line == line && other.column == column;

  @override
  int get hashCode => Object.hash(line, column);

  @override
  String toString() => isSynthetic() ? '<synthetic>' : '$line:$column';
}
