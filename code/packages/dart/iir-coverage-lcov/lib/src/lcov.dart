/// lcov-format exporter for `LineCoverageReport`.
///
/// The Dart lane of the reference `iir-coverage-lcov` crate:
/// drop-in CI integration with the lcov ecosystem (`genhtml`,
/// Codecov, SonarQube). Only the line-coverage subset is emitted
/// (`TN:`, `SF:`, `DA:`, `LF:`, `LH:`, `end_of_record`).
library;

import 'package:coding_adventures_iir_coverage/iir_coverage.dart';

/// Render [report] in lcov info-file format.
///
/// One record per distinct source file (sorted by path ascending).
/// Within each record, `DA:` lines are sorted by source line
/// ascending. The output ends with a final newline so it can be
/// concatenated with other lcov files.
///
/// ## Path sanitisation
///
/// lcov has **no escape mechanism** for the `SF:<path>` line, so any
/// `\r` or `\n` in a path is replaced with `_`, as is any literal
/// `end_of_record` substring (replaced with `end_of_record_`), to
/// make record-injection impossible. All other characters pass
/// through verbatim.
String toLcov(LineCoverageReport report) {
  // Group covered lines by source file with deterministic ordering.
  final byFile = <String, List<CoveredLine>>{};
  for (final cl in report.coveredLines) {
    (byFile[cl.file] ??= []).add(cl);
  }

  final out = StringBuffer();
  final files = byFile.keys.toList()..sort();
  for (final file in files) {
    final lines = byFile[file]!;
    // Per-file record header. Sanitise the path — see fn docs.
    out.write('TN:\n');
    out.write('SF:');
    out.write(_sanitisePath(file));
    out.write('\n');

    // DA: lines and counters.
    final linesFound = lines.length;
    var linesHit = 0;
    for (final cl in lines) {
      _writeDaLine(out, cl);
      // Zero-hit entries are unreachable in v1 (buildReport only
      // emits reached lines); the count stands ready for reports
      // that list unhit lines.
      // coverage:ignore-start
      if (cl.iirHitCount <= 0) {
        continue;
      }
      // coverage:ignore-end
      linesHit++;
    }
    out.write('LF:');
    out.write(linesFound);
    out.write('\n');
    out.write('LH:');
    out.write(linesHit);
    out.write('\n');
    out.write('end_of_record\n');
  }
  return out.toString();
}

void _writeDaLine(StringBuffer out, CoveredLine cl) {
  out.write('DA:');
  out.write(cl.line);
  out.write(',');
  out.write(cl.iirHitCount);
  out.write('\n');
}

String _sanitisePath(String path) {
  // Replace any newline / carriage-return with `_` to prevent
  // record-injection. Replace any literal `end_of_record`
  // substring for the same reason.
  final noNewlines = String.fromCharCodes([
    for (final c in path.runes) c == 0x0A || c == 0x0D ? 0x5F : c,
  ]);
  return noNewlines.replaceAll('end_of_record', 'end_of_record_');
}
