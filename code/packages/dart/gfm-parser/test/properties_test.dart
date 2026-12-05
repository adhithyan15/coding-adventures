/// Property tests for the gfm-parser lane over the in-lane `pbt`
/// package: determinism, shape laws, and content preservation over
/// generated Markdown. Fixed seeds.
library;

import 'package:coding_adventures_document_ast/document_ast.dart';
import 'package:coding_adventures_gfm_parser/gfm_parser.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

Gen<int> smallInt(int lo, int hi) =>
    Gen.integer(BigInt.from(lo), BigInt.from(hi)).map((i) => i.toInt());

const _words = ['alpha', 'beta', 'gamma', 'delta', 'hello', 'world', 'x', 'y'];

/// Plain inline content (no entities, escapes, or newlines, so every text
/// value stays a source substring).
Gen<String> plainInline() => Gen((rng) {
      final n = 1 + rng.bounded(4);
      final parts = <String>[];
      for (var i = 0; i < n; i++) {
        final pick = rng.bounded(6);
        if (pick == 0) {
          parts.add(_words[rng.bounded(_words.length)]);
        } else if (pick == 1) {
          parts.add('*${_words[rng.bounded(_words.length)]}*');
        } else if (pick == 2) {
          parts.add('**${_words[rng.bounded(_words.length)]}**');
        } else if (pick == 3) {
          parts.add('`${_words[rng.bounded(_words.length)]} code`');
        } else if (pick == 4) {
          parts.add('[${_words[rng.bounded(_words.length)]}](/url)');
        } else {
          parts.add('~~${_words[rng.bounded(_words.length)]}~~');
        }
      }
      return parts.join(' ');
    });

Gen<String> block() => Gen((rng) {
      final pick = rng.bounded(6);
      if (pick == 0) {
        final level = 1 + rng.bounded(6);
        return '${'#' * level} ${plainInline().sample(rng)}\n';
      }
      if (pick == 1) return '${plainInline().sample(rng)}\n';
      if (pick == 2) {
        final items = List<String>.generate(
            1 + rng.bounded(3), (_) => '- ${plainInline().sample(rng)}\n');
        return items.join();
      }
      if (pick == 3) {
        return '```info\ncode line\n```\n';
      }
      if (pick == 4) {
        return '> ${plainInline().sample(rng)}\n';
      }
      return '---\n';
    });

Gen<String> document() => Gen((rng) {
      final n = 1 + rng.bounded(4);
      final parts = <String>[];
      for (var i = 0; i < n; i++) {
        parts.add(block().sample(rng));
        if (rng.bounded(2) == 0) parts.add('\n');
      }
      return parts.join();
    });

void collectText(Node node, List<String> out) {
  if (node is TextNode) {
    out.add(node.value);
  } else if (node is EmphasisNode) {
    for (final c in node.children) {
      collectText(c, out);
    }
  } else if (node is StrongNode) {
    for (final c in node.children) {
      collectText(c, out);
    }
  } else if (node is StrikethroughNode) {
    for (final c in node.children) {
      collectText(c, out);
    }
  } else if (node is CodeSpanNode) {
    out.add(node.value);
  } else if (node is LinkNode) {
    for (final c in node.children) {
      collectText(c, out);
    }
  } else if (node is DocumentNode) {
    for (final c in node.children) {
      collectText(c, out);
    }
  } else if (node is HeadingNode) {
    for (final c in node.children) {
      collectText(c, out);
    }
  } else if (node is ParagraphNode) {
    for (final c in node.children) {
      collectText(c, out);
    }
  } else if (node is BlockquoteNode) {
    for (final c in node.children) {
      collectText(c, out);
    }
  } else if (node is ListNode) {
    for (final c in node.children) {
      collectText(c, out);
    }
  } else if (node is ListItemNode) {
    for (final c in node.children) {
      collectText(c, out);
    }
  }
}

void main() {
  group('properties', () {
    test('parse is deterministic', () {
      check(
        'determinism',
        checkProperty<String>(
          BigInt.from(401),
          PbtOptions(numTests: 200, seed: BigInt.from(401)),
          (rng) => document().sample(rng),
          (src) => parse(src) == parse(src),
        ),
      );
    });

    test('blank input yields no blocks', () {
      check(
        'blank-empty',
        checkProperty<String>(
          BigInt.from(402),
          PbtOptions(numTests: 100, seed: BigInt.from(402)),
          (rng) {
            const blanks = [' ', '\t', '\n', '  \n', '\n\n'];
            final n = rng.bounded(5);
            final parts = List<String>.generate(
                n, (_) => blanks[rng.bounded(blanks.length)]);
            return parts.join();
          },
          (src) => parse(src).children.isEmpty,
        ),
      );
    });

    test('heading levels survive', () {
      check(
        'heading-levels',
        checkProperty<int>(
          BigInt.from(403),
          PbtOptions(numTests: 60, seed: BigInt.from(403)),
          (rng) => 1 + rng.bounded(6),
          (level) {
            final doc = parse('${'#' * level} Title\n');
            if (doc.children.length != 1) return false;
            final first = doc.children[0];
            return first is HeadingNode && first.level == level;
          },
        ),
      );
    });

    test('text values stay source substrings', () {
      check(
        'content-preserved',
        checkProperty<String>(
          BigInt.from(404),
          PbtOptions(numTests: 200, seed: BigInt.from(404)),
          (rng) => document().sample(rng),
          (src) {
            final texts = <String>[];
            collectText(parse(src), texts);
            for (final t in texts) {
              // Code spans collapse edge spaces; the trimmed core stays.
              final core = t.trim();
              if (core.isNotEmpty && !src.contains(core)) return false;
            }
            return true;
          },
        ),
      );
    });

    test('tables keep shape', () {
      check(
        'table-shape',
        checkProperty<int>(
          BigInt.from(405),
          PbtOptions(numTests: 100, seed: BigInt.from(405)),
          (rng) => 1 + rng.bounded(3),
          (cols) {
            final header =
                '| ${List<String>.generate(cols, (i) => 'h$i').join(' | ')} |';
            final delim =
                '| ${List<String>.generate(cols, (_) => '---').join(' | ')} |';
            final row =
                '| ${List<String>.generate(cols, (i) => 'c$i').join(' | ')} |';
            final doc = parse('$header\n$delim\n$row\n');
            if (doc.children.length != 1) return false;
            final first = doc.children[0];
            if (first is! TableNode) return false;
            if (first.children.length != 2) return false;
            return first.children.every((r) => r.children.length == cols);
          },
        ),
      );
    });
  });
}
