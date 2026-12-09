/// Fuzz campaign for `coding_adventures_write_ahead_log`
/// over the in-lane `fuzz` package: hostile op streams must
/// match the record model in twin directories (same bytes,
/// same reads) and be deterministic.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_fuzz/coding_adventures_fuzz.dart';
import 'package:coding_adventures_write_ahead_log/write_ahead_log.dart';
import 'package:test/test.dart';

int _at(Uint8List input, int k) => input[k % input.length];

FuzzOutcome _target(Uint8List input, CoverageBitmap cov) {
  if (input.isEmpty) {
    return const OutcomePass();
  }
  cov.recordEdge(input[0] % 32);
  var j = 0;
  int b() {
    final v = _at(input, j);
    j++;
    return v;
  }

  List<int> bytes(int maxLen) {
    final len = b() % (maxLen + 1);
    return [for (var i = 0; i < len; i++) b()];
  }

  // Drives one directory; returns the observed trace plus final bytes.
  String run(String path) {
    final writer = WalWriter(path);
    var reader = WalReader(path);
    final written = <List<int>>[];
    var read = 0;
    final out = StringBuffer();
    final ops = 1 + (b() % 16);
    for (var i = 0; i < ops; i++) {
      cov.recordEdge(32 + (b() % 16));
      switch (b() % 3) {
        case 0:
          final record = bytes(24);
          writer.appendRecord(record);
          written.add(record);
          out.write('a${record.length};');
        case 1:
          final got = reader.readNext();
          if (read < written.length) {
            final want = written[read];
            read++;
            if (got == null || got.length != want.length) {
              return 'MODEL-MISMATCH';
            }
            for (var k = 0; k < want.length; k++) {
              if (got[k] != want[k]) {
                return 'MODEL-MISMATCH';
              }
            }
            out.write('r${got.length};');
          } else if (got != null) {
            return 'MODEL-MISMATCH';
          } else {
            out.write('n;');
          }
        default:
          // Fresh reader restarts from the front.
          reader = WalReader(path);
          read = 0;
          // Re-sync: re-read nothing yet; the model restarts too.
          out.write('o;');
      }
    }
    out.write(':${File(path).lengthSync()}');
    return out.toString();
  }

  try {
    final dir = Directory.systemTemp.createTempSync('wal-fuzz-');
    try {
      // Twin run: same ops, two directories.
      final mark = j;
      j = 0;
      final a = run('${dir.path}/a.wal');
      j = 0;
      final b2 = run('${dir.path}/b.wal');
      j = mark;
      if (a != b2) {
        // `o` (reopen) resets only the read cursor, so twins agree.
        return const OutcomeCrash('nondeterministic', ['run']);
      }
      if (a == 'MODEL-MISMATCH') {
        return const OutcomeCrash('model-mismatch', ['model']);
      }
      final fa = File('${dir.path}/a.wal').readAsBytesSync();
      final fb = File('${dir.path}/b.wal').readAsBytesSync();
      if (fa.length != fb.length) {
        return const OutcomeCrash('byte-mismatch', ['bytes']);
      }
      for (var i = 0; i < fa.length; i++) {
        if (fa[i] != fb[i]) {
          return const OutcomeCrash('byte-mismatch', ['bytes']);
        }
      }
      return const OutcomePass();
    } finally {
      dir.deleteSync(recursive: true);
    }
  } on FileSystemException {
    // No truncation ops run here, so any I/O failure is a bug —
    // but report it through the crash channel, not a throw.
    return const OutcomeCrash('unexpected-io-error', ['io']);
  }
}

void main() {
  group('fuzz', () {
    test('hostile op streams match the model in twins', () {
      final report = fuzzTarget(
        [
          Uint8List.fromList([0, 0, 1, 1, 2, 1, 0, 1]),
          Uint8List.fromList(List.filled(10, 1)),
          Uint8List.fromList([0, 2, 2, 0, 1, 1, 1]),
        ],
        FuzzOptions(maxIterations: 300, seed: BigInt.from(19707)),
        _target,
      );
      expect(
        report.crashes,
        isEmpty,
        reason: 'crashes: ${report.crashes.map((c) => c.signature).join(',')}',
      );
      expect(report.totalEdges, greaterThan(0));
    });
  });
}
