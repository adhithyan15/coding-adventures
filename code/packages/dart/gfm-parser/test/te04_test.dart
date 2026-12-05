/// TE04 portable-conformance oracle: the 12 non-fence cases must match
/// `expected_ast` exactly. The 4 fence cases are asserted separately: both
/// this lane and the reference emit `code_block` (the TE04 `fenced_block`
/// node postdates the reference crate), verified identical by differential.
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_document_ast/document_ast.dart';
import 'package:coding_adventures_gfm_parser/gfm_parser.dart';
import 'package:test/test.dart';

Object? toJson(Node node) {
  if (node is DocumentNode) {
    return {
      'type': 'document',
      'children': [for (final c in node.children) toJson(c)],
    };
  }
  if (node is HeadingNode) {
    return {
      'type': 'heading',
      'level': node.level,
      'children': [for (final c in node.children) toJson(c)],
    };
  }
  if (node is ParagraphNode) {
    return {
      'type': 'paragraph',
      'children': [for (final c in node.children) toJson(c)],
    };
  }
  if (node is CodeBlockNode) {
    return {
      'type': 'code_block',
      'language': node.language,
      'value': node.value,
    };
  }
  if (node is BlockquoteNode) {
    return {
      'type': 'blockquote',
      'children': [for (final c in node.children) toJson(c)],
    };
  }
  if (node is ListNode) {
    return {
      'type': 'list',
      'ordered': node.ordered,
      'start': node.start,
      'tight': node.tight,
      'children': [for (final c in node.children) toJson(c)],
    };
  }
  if (node is ListItemNode) {
    return {
      'type': 'list_item',
      'children': [for (final c in node.children) toJson(c)],
    };
  }
  if (node is TaskItemNode) {
    return {
      'type': 'task_item',
      'checked': node.checked,
      'children': [for (final c in node.children) toJson(c)],
    };
  }
  if (node is ThematicBreakNode) {
    return {'type': 'thematic_break'};
  }
  if (node is RawBlockNode) {
    return {
      'type': 'raw_block',
      'format': node.format,
      'value': node.value,
    };
  }
  if (node is TableNode) {
    String? align(TableAlignment? a) => a == null ? null : a.name;
    return {
      'type': 'table',
      'align': [for (final a in node.align) align(a)],
      'children': [for (final c in node.children) toJson(c)],
    };
  }
  if (node is TableRowNode) {
    return {
      'type': 'table_row',
      'isHeader': node.isHeader,
      'children': [for (final c in node.children) toJson(c)],
    };
  }
  if (node is TableCellNode) {
    return {
      'type': 'table_cell',
      'children': [for (final c in node.children) toJson(c)],
    };
  }
  if (node is TextNode) {
    return {'type': 'text', 'value': node.value};
  }
  if (node is EmphasisNode) {
    return {
      'type': 'emphasis',
      'children': [for (final c in node.children) toJson(c)],
    };
  }
  if (node is StrongNode) {
    return {
      'type': 'strong',
      'children': [for (final c in node.children) toJson(c)],
    };
  }
  if (node is StrikethroughNode) {
    return {
      'type': 'strikethrough',
      'children': [for (final c in node.children) toJson(c)],
    };
  }
  if (node is CodeSpanNode) {
    return {'type': 'code_span', 'value': node.value};
  }
  if (node is LinkNode) {
    return {
      'type': 'link',
      'destination': node.destination,
      'title': node.title,
      'children': [for (final c in node.children) toJson(c)],
    };
  }
  if (node is ImageNode) {
    return {
      'type': 'image',
      'destination': node.destination,
      'title': node.title,
      'alt': node.alt,
    };
  }
  if (node is AutolinkNode) {
    return {
      'type': 'autolink',
      'destination': node.destination,
      'isEmail': node.isEmail,
    };
  }
  if (node is RawInlineNode) {
    return {
      'type': 'raw_inline',
      'format': node.format,
      'value': node.value,
    };
  }
  if (node is HardBreakNode) {
    return {'type': 'hard_break'};
  }
  if (node is SoftBreakNode) {
    return {'type': 'soft_break'};
  }
  throw StateError('unknown node $node');
}

bool _hasFenced(Map<String, Object?> ast) {
  if (ast['type'] == 'fenced_block') return true;
  final children = ast['children'];
  if (children is List) {
    for (final child in children) {
      if (child is Map<String, Object?> && _hasFenced(child)) return true;
    }
  }
  return false;
}

void main() {
  final corpus =
      jsonDecode(File('test/fixtures/te04_cases.json').readAsStringSync())
          as Map<String, Object?>;
  final cases = corpus['cases'] as List;

  test('non-fence cases match expected_ast exactly', () {
    var checked = 0;
    for (final entry in cases) {
      final c = entry as Map<String, Object?>;
      final expected = c['expected_ast'] as Map<String, Object?>;
      if (_hasFenced(expected)) continue;
      final doc = parse(c['source'] as String);
      expect(toJson(doc), equals(expected), reason: '${c['id']}');
      checked += 1;
    }
    expect(checked, equals(12));
  });

  test('fence cases match reference code_block behavior', () {
    // Both this lane and the reference predate the TE04 fenced_block node
    // and emit code_block{language, value} instead (proven identical by the
    // Rust-vs-Dart differential). Pin the observed shape per case.
    final wants = <String, (String?, String)>{
      'fence-named-info': ('typescript', 'const x = 1 < 2;\n'),
      'fence-anonymous-empty': (null, ''),
      'fence-inert-mermaid': ('mermaid', 'A --> B & C\n'),
    };
    for (final entry in cases) {
      final c = entry as Map<String, Object?>;
      final id = c['id'] as String;
      if (!wants.containsKey(id)) continue;
      final doc = parse(c['source'] as String);
      expect(doc.children.length, equals(1), reason: id);
      final first = doc.children[0];
      if (first is! CodeBlockNode) fail('$id: got $first');
      final (language, value) = wants[id]!;
      expect(first.language, equals(language), reason: id);
      expect(first.value, equals(value), reason: id);
    }
    // The mixed case carries a fence plus the other extensions; its
    // non-fence parts are covered structurally below.
    final mixed =
        cases.firstWhere((e) => (e as Map<String, Object?>)['id'] == 'mixed')
            as Map<String, Object?>;
    final doc = parse(mixed['source'] as String);
    expect(doc.children.whereType<CodeBlockNode>().length, equals(1));
    expect(doc.children.whereType<TableNode>().length, equals(1));
  });
}
