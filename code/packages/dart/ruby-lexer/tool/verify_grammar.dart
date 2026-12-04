/// Dumps grammar_data.dart string contents for comparison against
/// tool/grammar_data.json (extracted from the Rust source).
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_grammar_tools/grammar_tools.dart';
import 'package:coding_adventures_ruby_lexer/src/grammar_data.dart'
    as grammar_data;

List<String> _defStrings(TokenDefinition d) {
  final out = [d.name, d.pattern];
  if (d.alias != null) out.add(d.alias!);
  return out;
}

List<String> _grammarStrings(TokenGrammar g) {
  final out = <String>[];
  for (final d in g.definitions) {
    out.addAll(_defStrings(d));
  }
  out.addAll(g.keywords);
  if (g.mode != null) out.add(g.mode!);
  for (final d in g.skipDefinitions) {
    out.addAll(_defStrings(d));
  }
  out.addAll(g.reservedKeywords);
  for (final d in g.errorDefinitions) {
    out.addAll(_defStrings(d));
  }
  for (final entry in g.groups.entries) {
    out.add(entry.key);
    out.add(entry.value.name);
    for (final d in entry.value.definitions) {
      out.addAll(_defStrings(d));
    }
  }
  if (g.startMode != null) out.add(g.startMode!);
  for (final t in g.transitions) {
    out.addAll(t.onTokens);
    if (t.onValue != null) out.add(t.onValue!);
    if (t.inMode != null) out.add(t.inMode!);
    for (final a in t.actions) {
      if (a is SetMode) out.add(a.mode);
    }
  }
  return out;
}

void main() {
  final grammars = [
    grammar_data.tokenGrammarForRelease('0.49')!,
    grammar_data.tokenGrammarForRelease('0.50')!,
    grammar_data.tokenGrammarForRelease('3.3.7')!,
  ];
  final strings = <String>[];
  for (final g in grammars) {
    strings.addAll(_grammarStrings(g));
  }
  final expected =
      jsonDecode(File('tool/grammar_data.json').readAsStringSync())
          as List<dynamic>;
  if (strings.length != expected.length) {
    print('COUNT MISMATCH: dart=${strings.length} rust=${expected.length}');
    exit(1);
  }
  var mismatches = 0;
  for (var i = 0; i < strings.length; i++) {
    if (strings[i] != expected[i]) {
      mismatches++;
      if (mismatches <= 5) {
        print('MISMATCH $i: dart=${strings[i].codeUnits} '
            'rust=${(expected[i] as String).codeUnits}');
      }
    }
  }
  print('strings=${strings.length} mismatches=$mismatches');
  if (mismatches > 0) exit(1);
}
