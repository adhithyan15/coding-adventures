/// Emit `lib/src/_grammar.dart` from `code/grammars/prolog/iso.grammar`.
///
/// Verifies the rule count (36), version (1), entry rule (`program`), and
/// rule-name order against the reference `_grammar.rs` before writing.
///
/// Run from the package root: `dart tool/emit_grammar.dart`.
library;

import 'dart:io';

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';

void main() {
  const dir = '../../../grammars/prolog';
  const ref = '../../rust/prolog-parser/src/_grammar.rs';
  final grammar = parseParserGrammar(
    File('$dir/iso.grammar').readAsStringSync(),
  );
  if (grammar.rules.length != 36) {
    throw StateError('rule count ${grammar.rules.length} != 36');
  }
  if (grammar.version != 1) {
    throw StateError('version ${grammar.version} != 1');
  }
  if (grammar.rules.first.name != 'program') {
    throw StateError('entry rule ${grammar.rules.first.name} != program');
  }
  // Rule names and order must match the reference codegen exactly.
  final refNames = RegExp(r'name: r#"([^"]+)"#')
      .allMatches(File(ref).readAsStringSync())
      .map((m) => m.group(1)!)
      .toList();
  final ownNames = grammar.rules.map((r) => r.name).toList();
  // The reference file also names tokens/rules inside bodies; filter to the
  // 36 top-level rule declarations by taking every declaration header.
  final declNames = RegExp(r'GrammarRule \{\s*name: r#"([^"]+)"#')
      .allMatches(File(ref).readAsStringSync())
      .map((m) => m.group(1)!)
      .toList();
  if (declNames.length != 36) {
    throw StateError('reference rule count ${declNames.length} != 36');
  }
  for (var i = 0; i < 36; i++) {
    if (declNames[i] != ownNames[i]) {
      throw StateError(
        'rule $i: ${ownNames[i]} != reference ${declNames[i]}',
      );
    }
  }
  if (refNames.isEmpty) throw StateError('reference names unreadable');
  final compiled = compileParserGrammar(
    grammar,
    sourceFile: 'iso.grammar',
  );
  File('lib/src/_grammar.dart').writeAsStringSync(compiled);
  stdout.writeln('emitted lib/src/_grammar.dart (36 rules)');
}
