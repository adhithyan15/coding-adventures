import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

import '../test/fixture_snapshot_integrity_test.dart';
import '../test/fixture_snapshot_node_test.dart';
import '../test/property_mutation_test.dart';
import '../test/public_api_conformance_test.dart';
import '../test/snapshot_codec_test.dart';
import '../test/snapshot_generator_test.dart';

Future<void> main(List<String> args) async {
  final suite = Suite();
  registerFixtureSnapshotIntegrityTests(suite);
  registerFixtureSnapshotNodeTests(suite);
  registerPropertyMutationTests(suite);
  registerPublicApiConformanceTests(suite);
  registerSnapshotCodecTests(suite);
  registerSnapshotGeneratorTests(suite);
  exitCode = await runMain(suite, args);
}
