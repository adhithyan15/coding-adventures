/// Documentation tests for `coding_adventures_write_ahead_log`:
/// the README snippet, exactly as written (against a scratch
/// file instead of the fixed path).
library;

import 'dart:io';

import 'package:coding_adventures_write_ahead_log/write_ahead_log.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final dir = Directory.systemTemp.createTempSync('wal-doc-');
      addTearDown(() => dir.deleteSync(recursive: true));
      final path = '${dir.path}/demo.wal';

      final writer = WalWriter(path);
      writer.appendRecord([1, 2, 3]);

      final reader = WalReader(path);
      final first = reader.readNext();
      expect(first, [1, 2, 3]);
    });
  });
}
