/// Property tests for `coding_adventures_write_ahead_log`
/// over the in-lane `pbt` package: record round-trips, the
/// every-truncation-point model, and interleaved append/read
/// walks. Fixed seeds.
library;

import 'dart:io';

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_write_ahead_log/write_ahead_log.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

List<int> _bytes(List<int> state, int maxLen) {
  final len = (_next(state) >> 16) % (maxLen + 1);
  return [for (var i = 0; i < len; i++) (_next(state) >> 16) % 256];
}

bool _equal(List<int> a, List<int> b) {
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

void main() {
  group('properties', () {
    test('record sequences round-trip', () {
      _check(
        'round trip',
        checkProperty<BigInt>(
          _b(19701),
          PbtOptions(numTests: 100, seed: _b(19701)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final dir = Directory.systemTemp.createTempSync('wal-prop-');
            try {
              final path = '${dir.path}/t.wal';
              final state = [seed.toInt() + 1];
              final records = [
                for (var i = 0, n = (_next(state) >> 16) % 6; i < n; i++)
                  _bytes(state, 40),
              ];
              final writer = WalWriter(path);
              for (final record in records) {
                writer.appendRecord(record);
              }
              final reader = WalReader(path);
              for (final record in records) {
                final got = reader.readNext();
                if (got == null || !_equal(got, record)) {
                  return false;
                }
              }
              return reader.readNext() == null;
            } finally {
              dir.deleteSync(recursive: true);
            }
          },
        ),
      );
    });

    test('every truncation point matches the model', () {
      _check(
        'truncation model',
        checkProperty<BigInt>(
          _b(19702),
          PbtOptions(numTests: 30, seed: _b(19702)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final dir = Directory.systemTemp.createTempSync('wal-trunc-');
            try {
              final state = [seed.toInt() + 1];
              final records = [
                for (var i = 0, n = 1 + ((_next(state) >> 16) % 4); i < n; i++)
                  _bytes(state, 12),
              ];
              // Record boundaries in the full file.
              final starts = <int>[];
              var end = 0;
              for (final record in records) {
                starts.add(end);
                end += 4 + record.length;
              }
              final full = '${dir.path}/full.wal';
              final writer = WalWriter(full);
              for (final record in records) {
                writer.appendRecord(record);
              }
              final fullBytes = File(full).readAsBytesSync();
              for (var cut = 0; cut <= fullBytes.length; cut++) {
                final path = '${dir.path}/cut$cut.wal';
                File(path).writeAsBytesSync(fullBytes.sublist(0, cut));
                final reader = WalReader(path);
                // Records fully before the cut read back whole.
                var idx = 0;
                while (idx < records.length &&
                    starts[idx] + 4 + records[idx].length <= cut) {
                  final got = reader.readNext();
                  if (got == null || !_equal(got, records[idx])) {
                    return false;
                  }
                  idx++;
                }
                if (idx == records.length) {
                  // Clean end (cut past the last byte or exactly there).
                  if (reader.readNext() != null) {
                    return false;
                  }
                } else if (cut < starts[idx] + 4) {
                  // Torn (or empty) length region: clean null.
                  if (reader.readNext() != null) {
                    return false;
                  }
                } else {
                  // Torn body: throws.
                  var threw = false;
                  try {
                    reader.readNext();
                  } on FileSystemException {
                    threw = true;
                  }
                  if (!threw) {
                    return false;
                  }
                }
              }
              return true;
            } finally {
              dir.deleteSync(recursive: true);
            }
          },
        ),
      );
    });

    test('interleaved appends and reads match the model', () {
      _check(
        'interleaved walk',
        checkProperty<BigInt>(
          _b(19703),
          PbtOptions(numTests: 100, seed: _b(19703)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final dir = Directory.systemTemp.createTempSync('wal-walk-');
            try {
              final path = '${dir.path}/t.wal';
              final state = [seed.toInt() + 1];
              int draw(int n) => (_next(state) >> 16) % n;
              final writer = WalWriter(path);
              final reader = WalReader(path);
              final written = <List<int>>[];
              var read = 0;
              final ops = 4 + draw(24);
              for (var i = 0; i < ops; i++) {
                if (draw(2) == 0) {
                  final record = _bytes(state, 20);
                  writer.appendRecord(record);
                  written.add(record);
                } else {
                  final got = reader.readNext();
                  if (read < written.length) {
                    if (got == null || !_equal(got, written[read])) {
                      return false;
                    }
                    read++;
                  } else if (got != null) {
                    return false;
                  }
                }
              }
              return true;
            } finally {
              dir.deleteSync(recursive: true);
            }
          },
        ),
      );
    });
  });
}
