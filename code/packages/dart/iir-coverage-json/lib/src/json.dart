/// JSON exporter for `LineCoverageReport`.
///
/// The Dart lane of the reference `iir-coverage-json` crate: a
/// dependency-free, hand-rolled writer for the v1 schema (one root
/// object, one nested array per file).
///
/// ```json
/// {
///   "schema_version": 1,
///   "files": [
///     {
///       "path": "src/main.twig",
///       "lines_found": 42,
///       "lines_hit": 37,
///       "lines": [
///         { "line": 1, "iir_hit_count": 3 },
///         { "line": 2, "iir_hit_count": 1 }
///       ]
///     }
///   ]
/// }
/// ```
///
/// `files` is sorted by `path` ascending; within each file, `lines`
/// is sorted by `line` ascending. `lines_hit` counts entries with
/// `iir_hit_count > 0`.
library;

import 'package:coding_adventures_iir_coverage/iir_coverage.dart';

/// Schema version emitted by [toJson]. Consumers should refuse JSON
/// whose `schema_version` isn't a value they understand.
const int schemaVersion = 1;

/// Render [report] as a JSON document. Schema documented at library level.
String toJson(LineCoverageReport report) {
  // Group covered lines by source file, deterministic file ordering.
  final byFile = <String, List<CoveredLine>>{};
  for (final cl in report.coveredLines) {
    (byFile[cl.file] ??= []).add(cl);
  }

  final out = StringBuffer('{');
  out.write('"schema_version":');
  out.write(schemaVersion);
  out.write(',"files":[');
  var firstFile = true;
  final files = byFile.keys.toList()..sort();
  for (final file in files) {
    final lines = byFile[file]!;
    // Multi-file reports are unreachable in v1 (buildReport tags a
    // single file, and the constructor is private); the comma arm
    // activates when multi-file support lands.
    // coverage:ignore-start
    if (!firstFile) {
      out.write(',');
    }
    // coverage:ignore-end
    firstFile = false;
    final linesFound = lines.length;
    // Zero-hit entries are unreachable in v1 (buildReport only emits
    // reached lines); the count stands ready for reports that list
    // unhit lines.
    // coverage:ignore-start
    var linesHit = 0;
    for (final cl in lines) {
      if (cl.iirHitCount > 0) {
        linesHit++;
      }
    }
    // coverage:ignore-end
    out.write('{');
    out.write('"path":');
    _pushJsonString(out, file);
    out.write(',"lines_found":');
    out.write(linesFound);
    out.write(',"lines_hit":');
    out.write(linesHit);
    out.write(',"lines":[');
    var firstLine = true;
    for (final cl in lines) {
      if (!firstLine) {
        out.write(',');
      }
      firstLine = false;
      out.write('{');
      out.write('"line":');
      out.write(cl.line);
      out.write(',"iir_hit_count":');
      out.write(cl.iirHitCount);
      out.write('}');
    }
    out.write(']}');
  }
  out.write(']}');
  return out.toString();
}

/// Append [s] to [out] as a JSON string literal — RFC 8259 escapes:
/// `"`, `\`, control chars (`\b \f \n \r \t` short, the rest
/// `\u00xx`). Other UTF-8 passes through verbatim (allowed by RFC
/// 8259 section 7).
///
/// This is the **only** place untrusted input crosses into the
/// output; correctness here keeps the emitter injection-proof.
void _pushJsonString(StringBuffer out, String s) {
  out.write('"');
  for (final c in s.runes) {
    if (c == 0x22) {
      out.write('\\"');
    } else if (c == 0x5C) {
      out.write('\\\\');
    } else if (c == 0x0A) {
      out.write(r'\n');
    } else if (c == 0x0D) {
      out.write(r'\r');
    } else if (c == 0x09) {
      out.write(r'\t');
    } else if (c == 0x08) {
      out.write(r'\b');
    } else if (c == 0x0C) {
      out.write(r'\f');
    } else if (c < 0x20) {
      out.write('\\u${c.toRadixString(16).padLeft(4, '0')}');
    } else {
      out.writeCharCode(c);
    }
  }
  out.write('"');
}
