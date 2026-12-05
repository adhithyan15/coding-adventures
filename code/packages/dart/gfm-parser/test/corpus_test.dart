/// CommonMark + TE04 corpus lock-in: every vendored example must dump
/// byte-identical to its golden. Goldens are Rust-driver outputs verified
/// identical to Dart at vendoring time (668/668); see `tool/regen_fixtures.dart`.
library;

import 'dart:io';

import 'package:coding_adventures_document_ast/document_ast.dart';
import 'package:coding_adventures_gfm_parser/gfm_parser.dart';
import 'package:test/test.dart';

void _esc(String s, StringBuffer out) {
  out.write('"');
  for (final c in s.runes) {
    switch (c) {
      case 0x5C:
        out.write('\\\\');
      case 0x22:
        out.write('\\"');
      case 0x0A:
        out.write('\\n');
      case 0x0D:
        out.write('\\r');
      case 0x09:
        out.write('\\t');
      default:
        if (c < 0x20 || c == 0x7F) {
          out.write('\\u{${c.toRadixString(16)}}');
        } else {
          out.writeCharCode(c);
        }
    }
  }
  out.write('"');
}

void _dumpBlock(BlockNode b, int depth, StringBuffer out) {
  final pad = depth.toString();
  if (b is DocumentNode) {
    out.writeln('$pad:document');
    for (final c in b.children) {
      _dumpBlock(c, depth + 1, out);
    }
  } else if (b is HeadingNode) {
    out.writeln('$pad:heading level=${b.level}');
    for (final c in b.children) {
      _dumpInline(c, depth + 1, out);
    }
  } else if (b is ParagraphNode) {
    out.writeln('$pad:paragraph');
    for (final c in b.children) {
      _dumpInline(c, depth + 1, out);
    }
  } else if (b is CodeBlockNode) {
    out.write('$pad:code_block lang=');
    if (b.language == null) {
      out.write('~');
    } else {
      _esc(b.language!, out);
    }
    out.write(' value=');
    _esc(b.value, out);
    out.writeln();
  } else if (b is BlockquoteNode) {
    out.writeln('$pad:blockquote');
    for (final c in b.children) {
      _dumpBlock(c, depth + 1, out);
    }
  } else if (b is ListNode) {
    out.writeln(
        '$pad:list ordered=${b.ordered} start=${b.start?.toString() ?? '~'} tight=${b.tight}');
    for (final c in b.children) {
      if (c is ListItemNode) {
        out.writeln('${depth + 1}:list_item');
        for (final cc in c.children) {
          _dumpBlock(cc, depth + 2, out);
        }
      } else if (c is TaskItemNode) {
        out.writeln('${depth + 1}:task_item checked=${c.checked}');
        for (final cc in c.children) {
          _dumpBlock(cc, depth + 2, out);
        }
      }
    }
  } else if (b is ListItemNode) {
    out.writeln('$pad:list_item');
    for (final c in b.children) {
      _dumpBlock(c, depth + 1, out);
    }
  } else if (b is TaskItemNode) {
    out.writeln('$pad:task_item checked=${b.checked}');
    for (final c in b.children) {
      _dumpBlock(c, depth + 1, out);
    }
  } else if (b is ThematicBreakNode) {
    out.writeln('$pad:thematic_break');
  } else if (b is RawBlockNode) {
    out.write('$pad:raw_block format=');
    _esc(b.format, out);
    out.write(' value=');
    _esc(b.value, out);
    out.writeln();
  } else if (b is TableNode) {
    final a = b.align
        .map((x) => x == null
            ? '~'
            : x == TableAlignment.left
                ? 'L'
                : x == TableAlignment.right
                    ? 'R'
                    : 'C')
        .join(',');
    out.writeln('$pad:table align=[$a]');
    for (final r in b.children) {
      out.writeln('${depth + 1}:table_row header=${r.isHeader}');
      for (final c in r.children) {
        out.writeln('${depth + 2}:table_cell');
        for (final cc in c.children) {
          _dumpInline(cc, depth + 3, out);
        }
      }
    }
  } else if (b is TableRowNode) {
    out.writeln('$pad:table_row header=${b.isHeader}');
    for (final c in b.children) {
      out.writeln('${depth + 1}:table_cell');
      for (final cc in c.children) {
        _dumpInline(cc, depth + 2, out);
      }
    }
  } else if (b is TableCellNode) {
    out.writeln('$pad:table_cell');
    for (final c in b.children) {
      _dumpInline(c, depth + 1, out);
    }
  }
}

void _dumpInline(InlineNode n, int depth, StringBuffer out) {
  final pad = depth.toString();
  if (n is TextNode) {
    out.write('$pad:text ');
    _esc(n.value, out);
    out.writeln();
  } else if (n is EmphasisNode) {
    out.writeln('$pad:emphasis');
    for (final c in n.children) {
      _dumpInline(c, depth + 1, out);
    }
  } else if (n is StrongNode) {
    out.writeln('$pad:strong');
    for (final c in n.children) {
      _dumpInline(c, depth + 1, out);
    }
  } else if (n is StrikethroughNode) {
    out.writeln('$pad:strikethrough');
    for (final c in n.children) {
      _dumpInline(c, depth + 1, out);
    }
  } else if (n is CodeSpanNode) {
    out.write('$pad:code_span ');
    _esc(n.value, out);
    out.writeln();
  } else if (n is LinkNode) {
    out.write('$pad:link dest=');
    _esc(n.destination, out);
    out.write(' title=');
    if (n.title == null) {
      out.write('~');
    } else {
      _esc(n.title!, out);
    }
    out.writeln();
    for (final c in n.children) {
      _dumpInline(c, depth + 1, out);
    }
  } else if (n is ImageNode) {
    out.write('$pad:image dest=');
    _esc(n.destination, out);
    out.write(' title=');
    if (n.title == null) {
      out.write('~');
    } else {
      _esc(n.title!, out);
    }
    out.write(' alt=');
    _esc(n.alt, out);
    out.writeln();
  } else if (n is AutolinkNode) {
    out.write('$pad:autolink dest=');
    _esc(n.destination, out);
    out.writeln(' email=${n.isEmail}');
  } else if (n is RawInlineNode) {
    out.write('$pad:raw_inline format=');
    _esc(n.format, out);
    out.write(' value=');
    _esc(n.value, out);
    out.writeln();
  } else if (n is HardBreakNode) {
    out.writeln('$pad:hard_break');
  } else if (n is SoftBreakNode) {
    out.writeln('$pad:soft_break');
  }
}

String dump(DocumentNode doc) {
  final buf = StringBuffer()..writeln('0:document');
  for (final c in doc.children) {
    _dumpBlock(c, 1, buf);
  }
  return buf.toString();
}

void main() {
  test('corpus matches goldens', () {
    final dir = Directory('test/fixtures/corpus');
    final inputs = dir.listSync().where((e) => e.path.endsWith('.md')).toList()
      ..sort((a, b) => a.path.compareTo(b.path));
    expect(inputs.length, equals(668));
    var failures = 0;
    String firstFailure = '';
    for (final input in inputs) {
      final src = File(input.path).readAsStringSync();
      final golden = File(input.path.replaceAll(RegExp(r'\.md$'), '.golden'))
          .readAsStringSync();
      final got = dump(parse(src));
      if (got != golden) {
        failures += 1;
        if (firstFailure.isEmpty) firstFailure = input.path;
      }
    }
    expect(failures, equals(0), reason: 'first: $firstFailure');
  });
}
