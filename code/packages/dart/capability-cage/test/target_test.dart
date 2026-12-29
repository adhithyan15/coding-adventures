/// The Spec 13 device categories and `web-storage:` targets, checked against
/// the shared fixtures.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_capability_cage/coding_adventures_capability_cage.dart';
import 'package:test/test.dart';

Map<String, dynamic> _fixture(String name) =>
    jsonDecode(File('../../../specs/fixtures/capability-security-v1/$name')
        .readAsStringSync()) as Map<String, dynamic>;

List<List<dynamic>> _rows(String key) =>
    (_fixture('targets.json')[key] as List).cast<List<dynamic>>();

Capability _capability(List<dynamic> row) => Capability(
      category: Category.parse(row[0] as String)!,
      action: Action.parse(row[1] as String)!,
      target: row[2] as String,
      justification: 'x',
    );

void main() {
  test('the taxonomy has 36 valid and 270 invalid pairs', () {
    var valid = 0;
    var invalid = 0;
    for (final category in Category.values) {
      for (final action in Action.values) {
        isValidCombination(category, action) ? valid++ : invalid++;
      }
    }
    expect((valid, invalid), (36, 270));
    expect(Category.parse('device'), isNull);
    expect(Category.parse('camera'), isNull);
    expect(isValidCombination(Category.audio, Action.read), isFalse);
  });

  test('grammar matches the shared fixture', () {
    expect(_rows('valid').length, greaterThanOrEqualTo(40));
    expect(_rows('invalid').length, greaterThanOrEqualTo(100));
    for (final row in _rows('valid')) {
      expect(_capability(row).target, row[2], reason: '$row');
    }
    for (final row in _rows('invalid')) {
      expect(() => _capability(row), throwsA(isA<InvalidTargetFormat>()),
          reason: '$row');
    }
  });

  test('a bad target rejects the whole manifest', () {
    for (final (category, action, target) in [
      ('hid', 'connect', '1050:*'),
      ('bluetooth', 'connect', 'service:*'),
      ('audio', 'write', 'studio*'),
      ('serial', 'write', '/dev/*'),
      ('serial', 'write', '/dev/tty*'),
      ('serial', 'read', '*'),
      ('serial', 'read', '/dev/../x'),
      ('serial', 'read', r'\\.\COM3'),
      ('clipboard', 'read', '*'),
      ('fs', 'read', 'web-storage:*'),
      ('fs', 'delete', 'web-storage:x'),
      ('audio', 'read', 'default'),
      ('device', 'write', 'default'),
      ('camera', 'read', 'default'),
    ]) {
      final manifest = jsonEncode({
        'version': 1,
        'capabilities': [
          {'category': 'fs', 'action': 'read', 'target': 'ok.txt'},
          {'category': category, 'action': action, 'target': target},
        ],
      });
      expect(() => Manifest.loadFromString(manifest),
          throwsA(isA<ManifestError>()),
          reason: '$category:$action:$target');
    }
  });

  test('matching follows the shared fixture', () {
    for (final row in _rows('match')) {
      expect(
        matchCapabilityTarget(
          Category.parse(row[0] as String)!,
          Action.parse(row[1] as String)!,
          row[2] as String,
          row[3] as String,
        ),
        row[4],
        reason: '$row',
      );
    }
    expect(matchTarget('*', 'web-storage:x'), isFalse);
    expect(matchTarget('**', 'web-storage:x'), isFalse);
  });

  // A backtracking expression needs minutes at this size; the default test
  // timeout is the guard, so no clock is read.
  test('long serial globs are checked without backtracking', () {
    const n = 100000;
    final stars = '*a' * n;
    bool valid(String target) =>
        isValidTarget(Category.serial, Action.read, target);
    expect(valid('/dev/ttyA$stars!'), isFalse);
    expect(valid('/dev/ttyA$stars'), isTrue);
    expect(
      matchCapabilityTarget(
          Category.serial, Action.read, '/dev/ttyA*', '/dev/ttyA$stars!'),
      isFalse,
    );
    expect(
      matchCapabilityTarget(Category.serial, Action.read, '/dev/ttyA$stars',
          '/dev/ttyA${'a' * n}'),
      isTrue,
    );
  }, timeout: const Timeout(Duration(seconds: 20)));

  test('device checks do not imply other actions', () {
    final manifest = Manifest([
      _capability(['clipboard', 'write', 'default']),
      _capability(['hid', 'connect', '1050:0407']),
    ]);
    expect(manifest.has(Category.clipboard, Action.write, 'default'), isTrue);
    expect(manifest.has(Category.clipboard, Action.read, 'default'), isFalse);
    expect(manifest.has(Category.hid, Action.connect, '1050:0408'), isFalse);
    final summary = manifest.capabilitySurfaceSummary();
    expect(summary.deviceCapabilities, 2);
    expect(isDeviceCategory(Category.gpu), isTrue);
    expect(isDeviceCategory(Category.fs), isFalse);
  });

  test('path providers refuse web storage even when granted', () async {
    Capability grant(String action, String target) =>
        _capability(['fs', action, target]);
    final manifest = Manifest([
      grant('read', 'web-storage:x'),
      grant('write', 'web-storage:x'),
      grant('create', '*'),
      grant('delete', '*'),
      grant('list', '*'),
    ]);
    const path = 'web-storage:x';
    for (final attempt in <Future<Object?> Function()>[
      () => readFile(manifest, path),
      () => writeFile(manifest, path, Uint8List(0)),
      () => createFile(manifest, path),
      () => deleteFile(manifest, path),
      () => listDir(manifest, path),
    ]) {
      await expectLater(attempt(), throwsA(isA<CapabilityViolationError>()));
    }
  });
}
