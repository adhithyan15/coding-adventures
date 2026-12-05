/// Copy the test fixtures the mirrors cross-check against.
///
/// Lane tests never read outside the package; this generator does.
/// Run from the package root: `dart tool/regen_fixtures.dart`.
library;

import 'dart:io';

void main() {
  var count = 0;
  void copy(String from, String to) {
    final dest = File(to);
    dest.parent.createSync(recursive: true);
    dest.writeAsBytesSync(File(from).readAsBytesSync());
    count++;
  }

  const grams = '../../../grammars/ruby';
  copy('$grams/releases.csv', 'test/fixtures/releases.csv');
  for (final r in ['0.49', '0.50', '3.3.5', '3.3.6', '3.3.7']) {
    copy('$grams/ruby$r.tokens', 'test/fixtures/pairs/ruby$r.tokens');
    copy('$grams/ruby$r.grammar', 'test/fixtures/pairs/ruby$r.grammar');
  }
  const ref = '../../rust/ruby-parser/tests/fixtures';
  for (final e in Directory('$ref/r0').listSync()) {
    if (e is File) {
      copy(e.path, 'test/fixtures/r0/${e.uri.pathSegments.last}');
    }
  }
  copy('$ref/ripper_oracle.rb', 'test/fixtures/ripper_oracle.rb');
  print('fixtures: $count files');
}
