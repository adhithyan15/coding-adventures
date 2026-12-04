/// Regenerate the differential-test fixtures from the reference sources.
///
/// Reads (repo-relative to this package):
/// - `../../rust/ruby-lexer/src/lib.rs` → `test/fixtures/lib_rs_literals.json`
///   (harvested string literals, sorted, deduped — mirrors
///   `lib_rs_literals`)
/// - `../../../grammars/ruby/corpus/**/*.rb` → `test/fixtures/corpus/grammars/`
/// - `../../rust/ruby-parser/tests/fixtures/**/*.rb` →
///   `test/fixtures/corpus/parser-fixtures/`
///
/// Run from the package root: `dart tool/regen_fixtures.dart`.
/// Lane tests never read outside the package; only this generator does.
library;

import 'dart:convert';
import 'dart:io';

import '../test/harvester.dart';

void main() {
  final libRs = File('../../rust/ruby-lexer/src/lib.rs').readAsStringSync();
  final literals = rustStringLiterals(libRs).toSet().toList()..sort();
  Directory('test/fixtures').createSync(recursive: true);
  File('test/fixtures/lib_rs_literals.json')
      .writeAsStringSync('${jsonEncode(literals)}\n');
  print('lib_rs_literals.json: ${literals.length} literals');

  var count = 0;
  void copyTree(String from, String to) {
    final src = Directory(from);
    if (!src.existsSync()) {
      print('MISSING: $from');
      exit(1);
    }
    for (final e in src.listSync(recursive: true).whereType<File>()) {
      if (!e.path.endsWith('.rb')) continue;
      final rel =
          e.uri.pathSegments.skip(src.uri.pathSegments.length - 1).join('/');
      final dest = File('$to/$rel');
      dest.parent.createSync(recursive: true);
      dest.writeAsBytesSync(e.readAsBytesSync());
      count++;
    }
  }

  copyTree('../../../grammars/ruby/corpus', 'test/fixtures/corpus/grammars');
  copyTree('../../rust/ruby-parser/tests/fixtures',
      'test/fixtures/corpus/parser-fixtures');
  print('corpus: $count .rb files');
}
