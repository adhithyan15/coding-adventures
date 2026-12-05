/// Shared helpers for the ruby-parser mirror suite.
library;

import 'dart:io';

import 'package:coding_adventures_ruby_parser/ruby_parser.dart';

/// `(effectiveKind, value)` per non-EOF token of [source] at [release].
List<(String, String)> releasePairs(String release, String source) {
  final (_, tokens) = tokenizeRubyAt(source, release, const FrontendBudgets());
  return [
    for (final t in tokens)
      if (t.type != TokenType.eof) (t.effectiveTypeName, t.value),
  ];
}

/// `KIND:value` per non-EOF token, space separated.
String releaseStream(String release, String source) =>
    releasePairs(release, source).map((e) => '${e.$1}:${e.$2}').join(' ');

/// Rule-name skeleton: rule names plus `'value'` leaves, pre-order.
List<String> skeleton(ASTNode node) {
  final out = <String>[node.ruleName];
  void walk(ASTNode n) {
    for (final child in n.children) {
      if (child is ASTNode) {
        out.add(child.ruleName);
        walk(child);
      } else if (child is Token) {
        out.add("'${child.value}'");
      }
    }
  }

  walk(node);
  return out;
}

/// Vendored `releases.csv` rows as
/// (release, date, source_ref, source_sha, grammar_status,
/// grammar_stage, grammar_subset).
List<List<String>> inventoryRows() {
  final lines = File('test/fixtures/releases.csv')
      .readAsLinesSync()
      .where((line) => !line.startsWith('#'))
      .toList();
  final header = lines.first.split(',');
  int col(String name) => header.indexOf(name);
  final cols = [
    col('release'),
    col('date'),
    col('source_ref'),
    col('source_sha'),
    col('grammar_status'),
    col('grammar_stage'),
    col('grammar_subset'),
  ];
  return [
    for (final line in lines.skip(1))
      [for (final c in cols) line.split(',')[c]],
  ];
}
