/// Regenerates `test/fixtures/te04_cases.json` from the TE04 spec corpus.
library;

import 'dart:io';

void main() {
  const src = '../../../specs/fixtures/gfm-extension-v1/cases.json';
  const dst = 'test/fixtures/te04_cases.json';
  File(dst).writeAsStringSync(File(src).readAsStringSync());
  stdout.writeln('regenerated $dst');
}
