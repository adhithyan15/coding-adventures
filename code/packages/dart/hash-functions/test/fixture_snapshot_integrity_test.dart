import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

import 'fixture_snapshot.dart';

void registerFixtureSnapshotIntegrityTests(Suite suite) {
  suite.add('snapshot-integrity/matches-neutral-corpus', (ctx) {
    final canonical = File(
      '../../../specs/fixtures/hash-functions-v1/cases.json',
    ).readAsBytesSync();
    expect(loadFixtureSnapshotBytes()).toEqual(canonical);
    return const Pass();
  });
}

Future<void> main(List<String> args) async {
  final suite = Suite();
  registerFixtureSnapshotIntegrityTests(suite);
  exitCode = await runMain(suite, args);
}
