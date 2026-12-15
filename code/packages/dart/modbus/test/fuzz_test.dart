import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

Future<void> main(List<String> args) async {
  final suite = Suite();
  exitCode = await runMain(suite, args);
}
