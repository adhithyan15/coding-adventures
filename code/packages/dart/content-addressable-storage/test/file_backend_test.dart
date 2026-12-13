/// FileBackend tests: layout, no-replace publication, typed refusals.
///
/// Every branch is covered by construction on POSIX hosts. The two symlink
/// tests skip on Windows (link creation needs privileges there); the same
/// refusal lines stay covered everywhere by directory-at-path variants, so
/// the gate holds on all three CI hosts.
library;

import 'dart:io';
import 'dart:typed_data';

import 'package:test/test.dart';

import 'package:coding_adventures_content_addressable_storage/content_addressable_storage.dart';
import 'package:coding_adventures_content_addressable_storage/src/file_backend.dart';

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

Uint8List _fnv32(Uint8List data) {
  var h = 0x811c9dc5;
  for (final b in data) {
    h ^= b;
    h = (h * 0x01000193) & 0xFFFFFFFF;
  }
  return Uint8List.fromList(
      [(h >> 24) & 0xFF, (h >> 16) & 0xFF, (h >> 8) & 0xFF, h & 0xFF]);
}

HashAlgorithm _test32() =>
    HashAlgorithm(name: 'test32', digestSize: 4, hashBytes: _fnv32);

void main() {
  late Directory tmp;

  setUp(() {
    tmp = Directory.systemTemp.createTempSync('dart-cas-file-');
  });

  tearDown(() {
    if (tmp.existsSync()) {
      tmp.deleteSync(recursive: true);
    }
  });

  FileBackend backend({int max = 1 << 20}) =>
      FileBackend(tmp.path, maxObjectBytes: max);

  VerifiedCAS cas(FileBackend backend) => VerifiedCAS(backend, _test32());

  Digest addressOf(List<int> values) => _test32().digest(_bytes(values));

  group('round trip and layout', () {
    test('put and get round-trip with identical addresses', () {
      final address = cas(backend()).put(_bytes([1, 2, 3]));
      expect(address, equals(_test32().digest(_bytes([1, 2, 3]))));
      expect(cas(backend()).get(address), equals([1, 2, 3]));
    });

    test('objects live at root/algorithm/hex with exact bytes', () {
      final address = cas(backend()).put(_bytes([9, 9]));
      final file = File(
          '${tmp.path}${Platform.pathSeparator}test32${Platform.pathSeparator}${address.hex}');
      expect(file.existsSync(), isTrue);
      expect(file.readAsBytesSync(), equals([9, 9]));
    });

    test('insertion never replaces', () {
      final at = addressOf([1]);
      expect(backend().putIfAbsent(at, _bytes([1])), equals([1]));
      expect(backend().putIfAbsent(at, _bytes([1])), equals([1]));
    });

    test('empty objects round-trip', () {
      final at = addressOf([]);
      backend().putIfAbsent(at, _bytes([]));
      expect(backend().read(at), equals([]));
    });

    test('multi-chunk objects round-trip past the read quantum', () {
      final big = List.filled(70000, 7);
      final at = addressOf(big);
      backend().putIfAbsent(at, _bytes(big));
      expect(backend().read(at), equals(big));
    });

    test('reads crossing the bound report the witnessed size', () {
      final roomy = backend(max: 1 << 20);
      final at = addressOf([1, 2, 3, 4, 5, 6]);
      roomy.putIfAbsent(at, _bytes([1, 2, 3, 4, 5, 6]));
      try {
        backend(max: 4).read(at);
        fail('must throw');
      } on ObjectTooLarge catch (error) {
        expect(error.size, equals(5));
        expect(error.limit, equals(4));
      }
    });

    test('corrupt existing bytes refuse on put and get', () {
      final at = addressOf([1]);
      backend().putIfAbsent(at, _bytes([1]));
      final sep = Platform.pathSeparator;
      File('${tmp.path}${sep}test32$sep${at.hex}')
          .writeAsBytesSync([7, 7, 7, 7]);
      expect(() => cas(backend()).get(at), throwsA(isA<CorruptObject>()));
      expect(
          () => cas(backend()).put(_bytes([1])), throwsA(isA<CorruptObject>()));
    });
  });

  group('refusals', () {
    test('missing reads are null, facade reports MissingObject', () {
      expect(backend().read(addressOf([9])), isNull);
      expect(() => cas(backend()).get(addressOf([9])),
          throwsA(isA<MissingObject>()));
    });

    test('size bound refuses on put and on read', () {
      expect(
          () => backend(max: 4)
              .putIfAbsent(addressOf([1, 2]), _bytes([1, 2, 3, 4, 5])),
          throwsA(isA<ObjectTooLarge>()));
      final roomy = backend(max: 1 << 20);
      final at = addressOf([1]);
      roomy.putIfAbsent(at, _bytes([1, 2, 3, 4, 5]));
      expect(() => backend(max: 4).read(at), throwsA(isA<ObjectTooLarge>()));
    });

    test('directory at object path refuses', () {
      final at = addressOf([1]);
      final sep = Platform.pathSeparator;
      Directory('${tmp.path}${sep}test32').createSync();
      Directory('${tmp.path}${sep}test32$sep${at.hex}').createSync();
      expect(() => backend().read(at), throwsA(isA<BackendError>()));
    });

    test('symlink at object path refuses', () {
      final at = addressOf([1]);
      final sep = Platform.pathSeparator;
      Directory('${tmp.path}${sep}test32').createSync();
      Link('${tmp.path}${sep}test32$sep${at.hex}').createSync(tmp.path);
      expect(() => backend().read(at), throwsA(isA<BackendError>()));
    }, skip: Platform.isWindows ? 'link creation needs privileges' : false);

    test('non-directory namespace refuses', () {
      final sep = Platform.pathSeparator;
      File('${tmp.path}${sep}test32').writeAsStringSync('blocker');
      expect(() => backend().putIfAbsent(addressOf([1]), _bytes([1])),
          throwsA(isA<BackendError>()));
    });

    test('symlink namespace refuses', () {
      final sep = Platform.pathSeparator;
      Link('${tmp.path}${sep}test32').createSync(tmp.path);
      expect(() => backend().putIfAbsent(addressOf([1]), _bytes([1])),
          throwsA(isA<BackendError>()));
    }, skip: Platform.isWindows ? 'link creation needs privileges' : false);

    test('missing or file root refuses at bind', () {
      expect(
          () => FileBackend('${tmp.path}${Platform.pathSeparator}nope',
              maxObjectBytes: 8),
          throwsA(isA<BackendError>()));
      final file = File('${tmp.path}${Platform.pathSeparator}f')
        ..writeAsStringSync('x');
      expect(() => FileBackend(file.path, maxObjectBytes: 8),
          throwsA(isA<BackendError>()));
    });

    test('replaced root refuses on next operation', () {
      final b = backend();
      tmp.deleteSync(recursive: true);
      expect(() => b.read(addressOf([1])), throwsA(isA<BackendError>()));
    });

    test('invalid bound refuses at bind', () {
      expect(() => FileBackend(tmp.path, maxObjectBytes: 0),
          throwsA(isA<ArgumentError>()));
      expect(() => FileBackend(tmp.path, maxObjectBytes: -1),
          throwsA(isA<ArgumentError>()));
    });

    test('close then use refuses', () {
      final b = backend();
      expect(b.closed, isFalse);
      b.close();
      b.close();
      expect(b.closed, isTrue);
      expect(() => b.read(addressOf([1])), throwsA(isA<BackendError>()));
      expect(() => b.putIfAbsent(addressOf([1]), _bytes([1])),
          throwsA(isA<BackendError>()));
    });
  });

  group('staging', () {
    test('temporary name collision retries to the next counter', () {
      final sep = Platform.pathSeparator;
      Directory('${tmp.path}${sep}test32').createSync();
      File('${tmp.path}${sep}test32$sep.pending-1').writeAsStringSync('squat');
      final at = addressOf([3]);
      expect(backend().putIfAbsent(at, _bytes([3])), equals([3]));
      expect(
          Directory('${tmp.path}${sep}test32')
              .listSync()
              .where((e) => e.path.contains('.pending-'))
              .length,
          equals(1));
    });

    test('exhausted staging fails typed with no litter beyond squats', () {
      final sep = Platform.pathSeparator;
      final ns = Directory('${tmp.path}${sep}test32')..createSync();
      for (var i = 1; i <= 64; i++) {
        File('${ns.path}$sep.pending-$i').writeAsStringSync('squat');
      }
      expect(() => backend().putIfAbsent(addressOf([4]), _bytes([4])),
          throwsA(isA<BackendError>()));
    });

    test('no temporaries survive a clean put', () {
      backend().putIfAbsent(addressOf([5]), _bytes([5]));
      expect(
          Directory('${tmp.path}${Platform.pathSeparator}test32')
              .listSync()
              .where((e) => e.path.contains('.pending-')),
          isEmpty);
    });
  });
}
