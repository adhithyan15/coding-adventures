/// Edge-case, contract, and boundary tests for `write-ahead-log`.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_write_ahead_log/write_ahead_log.dart';
import 'package:test/test.dart';

/// A fresh scratch file, deleted after the test.
String _scratch(String name) {
  final dir = Directory.systemTemp.createTempSync('wal-$name-');
  addTearDown(() => dir.deleteSync(recursive: true));
  return '${dir.path}/test.wal';
}

bool _bytesEqual(List<int> a, List<int> b) {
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
  group('round trips', () {
    test('empty, small, binary, and large records', () {
      final path = _scratch('roundtrip');
      final writer = WalWriter(path);
      final records = [
        <int>[],
        [1, 2, 3],
        [for (var i = 0; i < 256; i++) i],
        List.filled(100000, 0xab),
      ];
      for (final record in records) {
        writer.appendRecord(record);
      }
      final reader = WalReader(path);
      for (final record in records) {
        expect(_bytesEqual(reader.readNext()!, record), isTrue);
      }
      expect(reader.readNext(), isNull);
      expect(reader.readNext(), isNull);
    });

    test('byte-exact file layout', () {
      final path = _scratch('layout');
      WalWriter(path).appendRecord([1, 2, 3]);
      WalWriter(path).appendRecord([]);
      expect(
        File(path).readAsBytesSync(),
        [3, 0, 0, 0, 1, 2, 3, 0, 0, 0, 0],
      );
    });

    test('writer appends to existing content', () {
      final path = _scratch('append');
      File(path).writeAsBytesSync([9, 9]);
      WalWriter(path).appendRecord([7]);
      expect(
        File(path).readAsBytesSync(),
        [9, 9, 1, 0, 0, 0, 7],
      );
    });

    test('writer creates the file', () {
      final path = _scratch('create');
      expect(File(path).existsSync(), isFalse);
      WalWriter(path);
      expect(File(path).existsSync(), isTrue);
      expect(File(path).lengthSync(), 0);
    });

    test('reader sees later appends', () {
      final path = _scratch('later');
      final writer = WalWriter(path);
      writer.appendRecord([1]);
      final reader = WalReader(path);
      expect(reader.readNext(), [1]);
      expect(reader.readNext(), isNull);
      writer.appendRecord([2, 3]);
      expect(reader.readNext(), [2, 3]);
      expect(reader.readNext(), isNull);
    });
  });

  group('construction errors', () {
    test('reader on missing file throws', () {
      final path = _scratch('missing');
      expect(
          () => WalReader('$path-nope'), throwsA(isA<FileSystemException>()));
    });

    test('writer on bad path throws', () {
      final dir = Directory.systemTemp.createTempSync('wal-bad-');
      addTearDown(() => dir.deleteSync(recursive: true));
      expect(
        () => WalWriter('${dir.path}/no-such-dir/x.wal'),
        throwsA(isA<FileSystemException>()),
      );
    });
  });

  group('end of file', () {
    test('empty file reads null', () {
      final path = _scratch('empty');
      WalWriter(path);
      expect(WalReader(path).readNext(), isNull);
    });

    test('torn length prefixes read null and stick', () {
      for (final prefix in [
        [5],
        [5, 0],
        [5, 0, 0],
      ]) {
        final path = _scratch('tornlen${prefix.length}');
        File(path).writeAsBytesSync(prefix);
        final reader = WalReader(path);
        expect(reader.readNext(), isNull);
        expect(reader.readNext(), isNull);
      }
    });

    test('zero-length record reads empty, not null', () {
      final path = _scratch('zero');
      final writer = WalWriter(path);
      writer.appendRecord([]);
      writer.appendRecord([9]);
      final reader = WalReader(path);
      final first = reader.readNext();
      expect(first, isNotNull);
      expect(first, isEmpty);
      expect(reader.readNext(), [9]);
      expect(reader.readNext(), isNull);
    });
  });

  group('torn bodies', () {
    test('short body throws then sticks at null', () {
      final path = _scratch('tornbody');
      File(path).writeAsBytesSync([10, 0, 0, 0, 1, 2, 3, 4]);
      final reader = WalReader(path);
      expect(reader.readNext, throwsA(isA<FileSystemException>()));
      expect(reader.readNext(), isNull);
    });

    test('length with zero body bytes throws', () {
      final path = _scratch('nobody');
      File(path).writeAsBytesSync([1, 0, 0, 0]);
      expect(WalReader(path).readNext, throwsA(isA<FileSystemException>()));
    });

    test('earlier records survive a torn tail', () {
      final path = _scratch('tail');
      final writer = WalWriter(path);
      writer.appendRecord([1]);
      writer.appendRecord([2, 3]);
      File(path).writeAsBytesSync(
        [99, 0],
        mode: FileMode.append,
      );
      final reader = WalReader(path);
      expect(reader.readNext(), [1]);
      expect(reader.readNext(), [2, 3]);
      // Torn 2-byte length prefix: clean null, not a throw.
      expect(reader.readNext(), isNull);
    });
  });

  group('large values', () {
    test('one megabyte record', () {
      final path = _scratch('big');
      final data = Uint8List(1 << 20);
      for (var i = 0; i < data.length; i++) {
        data[i] = i & 0xff;
      }
      WalWriter(path).appendRecord(data);
      expect(_bytesEqual(WalReader(path).readNext()!, data), isTrue);
    });

    test('declared huge length with short body throws', () {
      final path = _scratch('huge');
      File(path).writeAsBytesSync([0xff, 0xff, 0xff, 0x7f, 1, 2]);
      expect(WalReader(path).readNext, throwsA(isA<FileSystemException>()));
    });

    test('huge declared length sticks at null after throwing', () {
      final path = _scratch('hugestick');
      // Length 0xd4bb91fb (~3.5 billion) with a 27-byte body:
      // bounded reads must reach EOF (not throw mid-span and
      // leave the position behind).
      File(path).writeAsBytesSync([
        0xfb,
        0x91,
        0xbb,
        0xd4,
        for (var i = 0; i < 27; i++) i,
      ]);
      final reader = WalReader(path);
      expect(reader.readNext, throwsA(isA<FileSystemException>()));
      expect(reader.readNext(), isNull);
      expect(reader.readNext(), isNull);
    });
  });
}
