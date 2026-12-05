/// Standalone CLI runner replaying `code/specs/fixtures/test-bootstrap-v1/cases.tfv`.
///
/// Supports `--seed <u64>`, `--sabotage always-pass` (for `warrant_negctl.py`),
/// and `--nocapture`.
library;

import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

File _resolveCorpusFile() {
  const rel = '../../../specs/fixtures/test-bootstrap-v1/cases.tfv';
  final fromCwd = File(rel);
  if (fromCwd.existsSync()) return fromCwd;

  final scriptDir = File.fromUri(Platform.script).parent;
  return File.fromUri(scriptDir.uri.resolve('../$rel'));
}

Future<void> main(List<String> args) async {
  final corpusFile = _resolveCorpusFile();
  if (!corpusFile.existsSync()) {
    stderr.writeln('self_corpus_runner: missing ${corpusFile.path}');
    exitCode = 1;
    return;
  }
  final records = parseTfvFile(corpusFile.readAsStringSync());
  final suite = buildSelfCorpusSuite(records);
  exitCode = await runMain(suite, args);
}
