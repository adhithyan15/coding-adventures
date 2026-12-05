import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

import '../test/fixture_snapshot_node_test.dart';
import '../test/property_mutation_test.dart';
import '../test/public_api_conformance_test.dart';
import '../test/snapshot_codec_test.dart';

void main() {
  final suite = Suite();
  registerFixtureSnapshotNodeTests(suite);
  registerPropertyMutationTests(suite);
  registerPublicApiConformanceTests(suite);
  registerSnapshotCodecTests(suite);

  final out = StringBuffer();
  final err = StringBuffer();
  final summary = suite.run(out: out, errOut: err);
  if (err.isNotEmpty) {
    print(err.toString());
  }
  print(out.toString());
  if (summary.exitCode != 0) {
    throw StateError('Node TAP suite failed');
  }
}
