import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

import '../test/starlark_compiler_conformance_test.dart';
import '../test/starlark_compiler_test.dart';

Future<void> main(List<String> args) async {
  final suite = Suite();
  registerStarlarkCompilerTests(suite);
  registerStarlarkCompilerConformanceTests(suite);
  exitCode = await runMain(suite, args);
}
