/// Emit `lib/src/_grammar.dart` from the versioned `.grammar` files.
///
/// Reads `code/grammars/ruby/ruby.grammar` (unversioned legacy),
/// `ruby<release>.grammar` for the five paired releases, and
/// `releases.csv` (INVENTORY + pair detection by file presence).
/// Verifies rule counts (82/17/18) and the reference's class sharing
/// (0.49=0.50, 3.3.5=3.3.6=3.3.7) before writing; class names
/// (`g_a553514a03dd`, `g_61144adc1177`) are pinned from the reference
/// `_grammar.rs`.
///
/// Run from the package root: `dart tool/emit_grammar.dart`.
library;

import 'dart:io';

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

const _releases = ['0.49', '0.50', '3.3.5', '3.3.6', '3.3.7'];

String _valueOf(String compiledFile) {
  const prefix = 'final parserGrammar = ';
  final start = compiledFile.indexOf(prefix);
  if (start < 0) throw StateError('emitter output changed shape');
  var value = compiledFile.substring(start + prefix.length);
  if (!value.endsWith(';\n')) throw StateError('emitter output changed shape');
  return value.substring(0, value.length - 2);
}

void main() {
  const dir = '../../../grammars/ruby';
  final legacy =
      parseParserGrammar(File('$dir/ruby.grammar').readAsStringSync());
  if (legacy.rules.length != 82) {
    throw StateError('legacy rule count ${legacy.rules.length} != 82');
  }
  ParserGrammar stripped(ParserGrammar g) =>
      ParserGrammar(version: g.version, rules: [
        for (final r in g.rules)
          GrammarRule(name: r.name, body: r.body, lineNumber: 0),
      ]);
  final values = <String, String>{};
  final counts = <String, int>{};
  for (final r in _releases) {
    final g =
        parseParserGrammar(File('$dir/ruby$r.grammar').readAsStringSync());
    // Sharing compares canonical forms (line numbers dropped), like
    // the reference generator; the emitted tables keep native numbers.
    values[r] = _valueOf(compileParserGrammar(stripped(g)));
    counts[r] = g.rules.length;
  }
  if (counts['0.49'] != 17 ||
      counts['0.50'] != 17 ||
      counts['3.3.5'] != 18 ||
      counts['3.3.6'] != 18 ||
      counts['3.3.7'] != 18) {
    throw StateError('release rule counts changed: $counts');
  }
  if (values['0.49'] != values['0.50']) {
    throw StateError('0.49/0.50 class sharing broken');
  }
  if (values['3.3.5'] != values['3.3.6'] ||
      values['3.3.6'] != values['3.3.7']) {
    throw StateError('3.3.x class sharing broken');
  }
  // Emit class tables from the first release of each class (native
  // line numbers, matching the reference generator).
  final classA =
      parseParserGrammar(File('$dir/ruby0.49.grammar').readAsStringSync());
  final classB =
      parseParserGrammar(File('$dir/ruby3.3.5.grammar').readAsStringSync());
  String emitted(ParserGrammar g) => _valueOf(compileParserGrammar(g));
  final emitA = emitted(classA);
  final emitB = emitted(classB);
  // Spot-check native line numbers against the reference tables.
  if (!emitA.contains('name: "program"') || !emitA.contains('lineNumber: 31')) {
    throw StateError('0.49 program rule shape changed');
  }
  if (!emitB.contains('lineNumber: 39')) {
    throw StateError('3.3.5 program rule line changed');
  }
  // Pair detection by file presence must yield exactly the five.
  final pairs = _releases
      .where((r) =>
          File('$dir/ruby$r.tokens').existsSync() &&
          File('$dir/ruby$r.grammar').existsSync())
      .toList();
  if (pairs.join(',') != _releases.join(',')) {
    throw StateError('pair set changed: $pairs');
  }
  // INVENTORY from releases.csv (release, grammar_stage), row order.
  final lines = File('$dir/releases.csv')
      .readAsLinesSync()
      .where((l) => !l.startsWith('#'))
      .toList();
  final header = lines.first.split(',');
  final relCol = header.indexOf('release');
  final stageCol = header.indexOf('grammar_stage');
  final inventory = <(String, String)>[];
  for (final line in lines.skip(1)) {
    final cells = line.split(',');
    inventory.add((cells[relCol], cells[stageCol]));
  }
  if (inventory.length != 1189) {
    throw StateError('inventory rows ${inventory.length} != 1189');
  }
  if (inventory.first.$1 != '0.49' || inventory.last.$1 != '4.1.0-preview1') {
    throw StateError('inventory endpoints changed');
  }

  final out = StringBuffer()
    ..writeln('// AUTO-GENERATED FILE - DO NOT EDIT')
    ..writeln(
        '// Sources: code/grammars/ruby/ruby.grammar + ruby<release>.grammar; inventory from releases.csv')
    ..writeln('// Regenerate with: dart tool/emit_grammar.dart')
    ..writeln('library;')
    ..writeln()
    ..writeln(
        "import 'package:coding_adventures_grammar_tools/grammar_tools.dart';")
    ..writeln()
    ..writeln('/// Releases with a pair, in inventory (date) order.')
    ..writeln('const List<String> parserSupportedReleases = [');
  for (final r in _releases) {
    out.writeln("  '$r',");
  }
  out
    ..writeln('];')
    ..writeln()
    ..writeln(
        '/// Every inventory row as (release, grammar_stage), in inventory order.')
    ..writeln('const List<(String, String)> parserInventory = [');
  for (final row in inventory) {
    out.writeln("  ('${row.$1}', '${row.$2}'),");
  }
  out
    ..writeln('];')
    ..writeln()
    ..writeln('/// The compiled parser grammar of one paired release.')
    ..writeln('ParserGrammar? parserGrammarForRelease(String release) {')
    ..writeln('  return switch (release) {')
    ..writeln("    '0.49' || '0.50' => _parserGrammarA553514a03dd(),")
    ..writeln(
        "    '3.3.5' || '3.3.6' || '3.3.7' => _parserGrammar61144adc1177(),")
    ..writeln('    _ => null,')
    ..writeln('  };')
    ..writeln('}')
    ..writeln()
    ..writeln('/// The deduplicated class of one paired release.')
    ..writeln('String? parserGrammarClassForRelease(String release) {')
    ..writeln('  return switch (release) {')
    ..writeln("    '0.49' || '0.50' => 'g_a553514a03dd',")
    ..writeln("    '3.3.5' || '3.3.6' || '3.3.7' => 'g_61144adc1177',")
    ..writeln('    _ => null,')
    ..writeln('  };')
    ..writeln('}')
    ..writeln()
    ..writeln('/// The unversioned legacy grammar (not reachable by release).')
    ..writeln(
        'ParserGrammar unversionedParserGrammar() => _parserGrammarLegacy();')
    ..writeln()
    ..writeln(
        'ParserGrammar _parserGrammarLegacy() => ${_valueOf(compileParserGrammar(legacy))};')
    ..writeln()
    ..writeln('ParserGrammar _parserGrammarA553514a03dd() => $emitA;')
    ..writeln()
    ..writeln('ParserGrammar _parserGrammar61144adc1177() => $emitB;')
    ..writeln();
  Directory('lib/src').createSync(recursive: true);
  File('lib/src/_grammar.dart').writeAsStringSync(out.toString());
  print('wrote lib/src/_grammar.dart '
      '(legacy ${legacy.rules.length} rules, inventory ${inventory.length})');
}
