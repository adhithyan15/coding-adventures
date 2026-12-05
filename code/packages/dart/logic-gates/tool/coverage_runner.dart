import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

import '../test/combinational_test.dart';
import '../test/gates_exhaustive_test.dart';
import '../test/gates_test.dart';
import '../test/hardening_test.dart';
import '../test/sequential_test.dart';

Future<void> main(List<String> args) async {
  final suite = Suite();
  registerCombinationalTests(suite);
  registerGatesExhaustiveTests(suite);
  registerGatesTests(suite);
  registerHardeningTests(suite);
  registerSequentialTests(suite);
  exitCode = await runMain(suite, args);
}
