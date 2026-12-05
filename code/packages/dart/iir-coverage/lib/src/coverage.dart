/// IIR-level coverage projection.
///
/// The Dart lane of the reference `iir-coverage` crate: given an
/// [iir.IIRModule] (each function carrying a `sourceMap` lockstep
/// with `instructions`) and an [ExecutionTrace] (per-function set of
/// reached instruction indices), [buildReport] projects the trace
/// back to source lines.
///
/// The trace is a **set** of indices, not a count: "reached at least
/// once", never a frequency. Synthetic source positions are dropped:
/// they map to no source line.
library;

import 'package:coding_adventures_interpreter_ir/interpreter_ir.dart' as iir;

/// One source line that was reached during execution.
class CoveredLine {
  /// Create a covered-line record.
  const CoveredLine({
    required this.file,
    required this.line,
    required this.iirHitCount,
  });

  /// Source-file path, exactly as supplied to [buildReport].
  final String file;

  /// 1-based source line number.
  final int line;

  /// Number of *distinct* IIR instruction indices at this source line
  /// that were executed. This is **not** an execution frequency.
  final int iirHitCount;

  @override
  bool operator ==(Object other) =>
      other is CoveredLine &&
      other.file == file &&
      other.line == line &&
      other.iirHitCount == iirHitCount;

  @override
  int get hashCode => Object.hash(file, line, iirHitCount);
}

/// Source-line coverage from an IIR execution trace plus source maps.
class LineCoverageReport {
  LineCoverageReport._(List<CoveredLine> coveredLines)
      : _coveredLines = List.of(coveredLines);

  /// An empty report (ports the reference's derived `Default`).
  factory LineCoverageReport.empty() => LineCoverageReport._([]);

  /// All `(file, line)` pairs reached during execution, in
  /// `(file, line)` ascending order.
  final List<CoveredLine> _coveredLines;

  /// Borrow the underlying covered lines.
  List<CoveredLine> get coveredLines => List.unmodifiable(_coveredLines);

  /// Return the sorted list of covered line numbers for [path].
  ///
  /// Returns an empty list if [path] does not appear in the report.
  List<int> linesForFile(String path) => [
        for (final cl in _coveredLines)
          if (cl.file == path) cl.line,
      ];

  /// Total number of distinct `(file, line)` pairs that were reached.
  int totalLinesCovered() => _coveredLines.length;

  /// All distinct source-file paths in the report, sorted ascending.
  List<String> files() {
    final out = [for (final cl in _coveredLines) cl.file];
    out.sort();
    return out.toSet().toList();
  }

  /// Sum of `iirHitCount` across all covered lines: a rough
  /// "instructions executed" metric.
  int totalIirHits() {
    var sum = 0;
    for (final cl in _coveredLines) {
      sum += cl.iirHitCount;
    }
    return sum;
  }

  @override
  bool operator ==(Object other) =>
      other is LineCoverageReport &&
      _linesEqual(other._coveredLines, _coveredLines);

  @override
  int get hashCode => Object.hashAll(_coveredLines);
}

bool _linesEqual(List<CoveredLine> a, List<CoveredLine> b) {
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

/// One execution trace: per-function set of IIR instruction indices
/// (instruction pointers) reached at least once.
typedef ExecutionTrace = Map<String, Set<int>>;

/// Errors raised by [buildReport].
///
/// The reference marks this enum `non_exhaustive` for future growth;
/// Dart has no equivalent, so matching here is exhaustive.
sealed class CoverageError implements Exception {
  const CoverageError();
}

/// The trace referenced a function name that the module does not
/// declare (usually trace/module skew).
final class UnknownFunction extends CoverageError {
  /// Create the error.
  const UnknownFunction(this.name);

  /// The offending function name.
  final String name;

  @override
  bool operator ==(Object other) =>
      other is UnknownFunction && other.name == name;

  @override
  int get hashCode => Object.hash(runtimeType, name);

  @override
  String toString() => 'trace references unknown function `$name`';
}

/// The trace referenced an instruction index past the end of the
/// function's instruction list (usually trace/module skew).
final class IpOutOfBounds extends CoverageError {
  /// Create the error.
  const IpOutOfBounds({
    required this.function,
    required this.ip,
    required this.instructionCount,
  });

  /// Function name.
  final String function;

  /// Out-of-bounds IP.
  final int ip;

  /// The function's actual instruction count.
  final int instructionCount;

  @override
  bool operator ==(Object other) =>
      other is IpOutOfBounds &&
      other.function == function &&
      other.ip == ip &&
      other.instructionCount == instructionCount;

  @override
  int get hashCode => Object.hash(runtimeType, function, ip, instructionCount);

  @override
  String toString() => 'trace references IP $ip in `$function` but it '
      'has only $instructionCount instructions';
}

/// A function's `sourceMap` length disagrees with its `instructions`
/// length (lockstep violated).
final class SourceMapDriftedFromInstructions extends CoverageError {
  /// Create the error.
  const SourceMapDriftedFromInstructions({
    required this.function,
    required this.instructionsLen,
    required this.sourceMapLen,
  });

  /// Function name.
  final String function;

  /// Length of `instructions`.
  final int instructionsLen;

  /// Length of `source_map`.
  final int sourceMapLen;

  @override
  bool operator ==(Object other) =>
      other is SourceMapDriftedFromInstructions &&
      other.function == function &&
      other.instructionsLen == instructionsLen &&
      other.sourceMapLen == sourceMapLen;

  @override
  int get hashCode =>
      Object.hash(runtimeType, function, instructionsLen, sourceMapLen);

  @override
  String toString() => 'function `$function` has $instructionsLen '
      'instructions but $sourceMapLen source-map entries '
      '(lockstep violated)';
}

/// Project an execution trace through [module]'s source maps and
/// return a [LineCoverageReport] tagging every covered line with
/// [sourceFile].
///
/// Synthetic source positions are dropped: they correspond to no
/// source line.
///
/// Throws [UnknownFunction] when the trace mentions a function not in
/// [module], [IpOutOfBounds] when it mentions an IP past a
/// function's end, and [SourceMapDriftedFromInstructions] when a
/// function's `sourceMap` disagrees in length with `instructions`.
///
/// When several trace entries are invalid, the reported error follows
/// the trace's iteration order (insertion order for map literals);
/// the reference iterates a `HashMap`, so its choice among several
/// bad entries is nondeterministic.
LineCoverageReport buildReport(
  iir.IIRModule module,
  ExecutionTrace trace,
  String sourceFile,
) {
  // Index functions by name once for O(1) lookup during projection.
  final byName = <String, iir.IIRFunction>{};
  for (final f in module.functions) {
    byName[f.name] = f;
  }

  // Aggregate hits per line, keeping (function, IP) pairs in a set so
  // each distinct IIR instruction counts once.
  final perLine = <int, Set<(String, int)>>{};

  for (final entry in trace.entries) {
    final fnName = entry.key;
    final ips = entry.value;
    final func = byName[fnName];
    if (func == null) {
      throw UnknownFunction(fnName);
    }

    if (func.instructions.length != func.sourceMap.length) {
      throw SourceMapDriftedFromInstructions(
        function: fnName,
        instructionsLen: func.instructions.length,
        sourceMapLen: func.sourceMap.length,
      );
    }

    for (final ip in ips) {
      // Negative IPs are unrepresentable in the reference (`usize`);
      // fail closed with the lane error rather than a RangeError.
      if (ip < 0 || ip >= func.instructions.length) {
        throw IpOutOfBounds(
          function: fnName,
          ip: ip,
          instructionCount: func.instructions.length,
        );
      }
      final loc = func.sourceMap[ip];
      // Drop synthetic positions — they don't map to any source line.
      if (loc.isSynthetic()) {
        continue;
      }
      // De-dup by (function, IP) so a given IIR instruction counts at
      // most once even if the trace adds it twice.
      (perLine[loc.line] ??= {}).add((fnName, ip));
    }
  }

  final lines = perLine.keys.toList()..sort();
  return LineCoverageReport._([
    for (final line in lines)
      CoveredLine(
        file: sourceFile,
        line: line,
        iirHitCount: _saturateU32(perLine[line]!.length),
      ),
  ]);
}

/// Saturate a hit count at `u32::MAX`, like the reference's
/// `u32::try_from(len).unwrap_or(u32::MAX)`.
int _saturateU32(int n) {
  // coverage:ignore-start
  if (n > 0xFFFFFFFF) {
    return 0xFFFFFFFF;
  }
  // coverage:ignore-end
  return n;
}
