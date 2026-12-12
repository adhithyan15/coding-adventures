import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

import '../tool/generate_fixture_snapshot.dart';
import '../tool/snapshot_codec.dart';

void registerSnapshotGeneratorTests(Suite suite) {
  suite.add('snapshot-generator/preserves-arbitrary-fixture-bytes', (ctx) {
    final directory = Directory.systemTemp.createTempSync('dt17-snapshot-');
    try {
      final input =
          File('${directory.path}${Platform.pathSeparator}input.json');
      final output =
          File('${directory.path}${Platform.pathSeparator}snapshot.dart');
      final bytes =
          Uint8List.fromList(const [0x7b, 0xff, 0x00, 0x0d, 0x0a, 0x7d]);
      input.writeAsBytesSync(bytes);

      generateFixtureSnapshot(input: input, output: output);
      final generated = output.readAsStringSync();
      final chunks = RegExp("'([A-Za-z0-9+/=]*)'")
          .allMatches(generated)
          .map((match) => match.group(1)!)
          .toList();

      expect(utf8.encode(generated).length).toBeGreaterThan(bytes.length);
      expect(decodeFixtureSnapshot(chunks)).toEqual(bytes);
    } finally {
      directory.deleteSync(recursive: true);
    }
    return const Pass();
  });
}

Future<void> main(List<String> args) async {
  final suite = Suite();
  registerSnapshotGeneratorTests(suite);
  exitCode = await runMain(suite, args);
}
