import 'dart:io';

import 'package:coding_adventures_document_ast/document_ast.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectListEquals<T>(List<T> actual, List<T> expected) {
  expect(actual.length).toBe(expected.length);
  for (var i = 0; i < expected.length; i++) {
    expect(actual[i] == expected[i]).toBeTruthy();
  }
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('block-nodes/builds-core-te00-document-structure', (_) {
      final heading = HeadingNode(1, [TextNode('Document AST')]);
      final paragraph = ParagraphNode([
        TextNode('Hello '),
        EmphasisNode([TextNode('portable')]),
        const SoftBreakNode(),
        StrongNode([TextNode('world')]),
      ]);
      final document = DocumentNode([heading, paragraph]);

      expect(document.type).toBe('document');
      expect(document.children).toHaveLength(2);
      expect(document.children.first).toBe(heading);
      expect(heading.type).toBe('heading');
      expect(heading.level).toBe(1);
      expect(paragraph.type).toBe('paragraph');
      expect(paragraph.children.map((node) => node.type).toList()).toEqual([
        'text',
        'emphasis',
        'soft_break',
        'strong',
      ]);
      return const Pass();
    })
    ..add('block-nodes/supports-heading-levels-and-rejects-invalid', (_) {
      for (var level = 1; level <= 6; level++) {
        expect(HeadingNode(level, []).level).toBe(level);
      }
      expect(() => HeadingNode(0, [])).toThrow(ArgumentError);
      expect(() => HeadingNode(7, [])).toThrow(ArgumentError);
      return const Pass();
    })
    ..add('block-nodes/represents-literal-quotation-and-raw-blocks', (_) {
      final code = CodeBlockNode(language: 'dart', value: 'final x = 1;\n');
      final unlabelled = CodeBlockNode(language: null, value: 'plain\n');
      final quote = BlockquoteNode([
        ParagraphNode([TextNode('quoted')]),
        BlockquoteNode([]),
      ]);
      final raw = RawBlockNode(format: 'latex', value: r'\textbf{bold}');

      expect(code.type).toBe('code_block');
      expect(code.language).toBe('dart');
      expect(code.value.endsWith('\n')).toBeTruthy();
      expect(unlabelled.language).toBeNull();
      expect(quote.type).toBe('blockquote');
      expect(quote.children.last.type).toBe('blockquote');
      expect(raw.type).toBe('raw_block');
      expect(raw.format).toBe('latex');
      expect(raw.value).toBe(r'\textbf{bold}');
      expect(const ThematicBreakNode().type).toBe('thematic_break');
      return const Pass();
    })
    ..add('block-nodes/represents-regular-and-task-list-items', (_) {
      final regular = ListItemNode([
        ParagraphNode([TextNode('first')]),
      ]);
      final task = TaskItemNode(
        checked: true,
        children: [
          ParagraphNode([TextNode('ship it')])
        ],
      );
      final unordered = ListNode(
        ordered: false,
        start: null,
        tight: true,
        children: [regular, task],
      );
      final ordered = ListNode(
        ordered: true,
        start: 42,
        tight: false,
        children: [regular],
      );

      expect(unordered.type).toBe('list');
      expect(unordered.children.map((node) => node.type).toList()).toEqual([
        'list_item',
        'task_item',
      ]);
      expect(unordered.start).toBeNull();
      expect(unordered.tight).toBeTruthy();
      expect(task.checked).toBeTruthy();
      expect(ordered.start).toBe(42);
      expect(ordered.ordered).toBeTruthy();
      return const Pass();
    })
    ..add('block-nodes/represents-stabilized-table-model', (_) {
      final header = TableRowNode(
        isHeader: true,
        children: [
          TableCellNode([TextNode('Name')])
        ],
      );
      final body = TableRowNode(
        isHeader: false,
        children: [
          TableCellNode([
            StrongNode([TextNode('Ada')])
          ]),
        ],
      );
      final table = TableNode(
        align: [TableAlignment.left],
        children: [header, body],
      );

      expect(table.type).toBe('table');
      _expectListEquals(table.align, [TableAlignment.left]);
      expect(table.children).toHaveLength(2);
      expect(table.children.first.type).toBe('table_row');
      expect(table.children.first.isHeader).toBeTruthy();
      expect(table.children.first.children.first.type).toBe('table_cell');
      expect(table.children.last.children.first.children.first.type)
          .toBe('strong');
      expect(TableAlignment.values.map((value) => value.name).toList())
          .toEqual([
        'left',
        'right',
        'center',
      ]);
      return const Pass();
    })
    ..add('inline-nodes/represents-text-and-nested-formatting', (_) {
      final text = TextNode('Hello & κόσμε');
      final emphasis = EmphasisNode([text, CodeSpanNode('&amp;')]);
      final strong = StrongNode([emphasis]);
      final strike = StrikethroughNode([strong]);

      expect(text.type).toBe('text');
      expect(text.value).toBe('Hello & κόσμε');
      expect(emphasis.type).toBe('emphasis');
      expect((emphasis.children.last as CodeSpanNode).value).toBe('&amp;');
      expect(strong.type).toBe('strong');
      expect(strike.type).toBe('strikethrough');
      return const Pass();
    })
    ..add('inline-nodes/represents-resolved-links-images-and-autolinks', (_) {
      final link = LinkNode(
        destination: 'https://example.com',
        title: 'Example',
        children: [TextNode('visit')],
      );
      final untitled = LinkNode(
        destination: '/relative',
        title: null,
        children: [],
      );
      final image = ImageNode(
        destination: 'cat.png',
        title: null,
        alt: 'a tabby cat',
      );
      final email = AutolinkNode(
        destination: 'user@example.com',
        isEmail: true,
      );
      final url = AutolinkNode(
        destination: 'https://example.com',
        isEmail: false,
      );

      expect(link.type).toBe('link');
      expect(link.title).toBe('Example');
      expect(link.children.single.type).toBe('text');
      expect(untitled.title).toBeNull();
      expect(image.type).toBe('image');
      expect(image.alt).toBe('a tabby cat');
      expect(email.type).toBe('autolink');
      expect(email.isEmail).toBeTruthy();
      expect(url.isEmail).toBeFalsy();
      return const Pass();
    })
    ..add('inline-nodes/represents-raw-content-and-break-leaves', (_) {
      final raw = RawInlineNode(format: 'html', value: '<em>raw</em>');
      const hard = HardBreakNode();
      const soft = SoftBreakNode();

      expect(raw.type).toBe('raw_inline');
      expect(raw.format).toBe('html');
      expect(raw.value).toBe('<em>raw</em>');
      expect(hard.type).toBe('hard_break');
      expect(soft.type).toBe('soft_break');
      return const Pass();
    })
    ..add('sealed-discriminators/covers-every-block-node-discriminator', (_) {
      final nodes = <BlockNode>[
        DocumentNode([]),
        HeadingNode(1, []),
        ParagraphNode([]),
        CodeBlockNode(language: null, value: ''),
        BlockquoteNode([]),
        ListNode(ordered: false, start: null, tight: true, children: []),
        ListItemNode([]),
        TaskItemNode(checked: false, children: []),
        const ThematicBreakNode(),
        RawBlockNode(format: 'html', value: ''),
        TableNode(align: [], children: []),
        TableRowNode(isHeader: false, children: []),
        TableCellNode([]),
      ];

      expect(nodes.map(_classify).toList()).toEqual([
        'document',
        'heading',
        'paragraph',
        'code_block',
        'blockquote',
        'list',
        'list_item',
        'task_item',
        'thematic_break',
        'raw_block',
        'table',
        'table_row',
        'table_cell',
      ]);
      return const Pass();
    })
    ..add('sealed-discriminators/covers-every-inline-node-discriminator', (_) {
      final nodes = <InlineNode>[
        TextNode(''),
        EmphasisNode([]),
        StrongNode([]),
        StrikethroughNode([]),
        CodeSpanNode(''),
        LinkNode(destination: '/', title: null, children: []),
        ImageNode(destination: '/', title: null, alt: ''),
        AutolinkNode(destination: 'x@y.example', isEmail: true),
        RawInlineNode(format: 'html', value: ''),
        const HardBreakNode(),
        const SoftBreakNode(),
      ];

      expect(nodes.map(_classify).toList()).toEqual([
        'text',
        'emphasis',
        'strong',
        'strikethrough',
        'code_span',
        'link',
        'image',
        'autolink',
        'raw_inline',
        'hard_break',
        'soft_break',
      ]);
      return const Pass();
    })
    ..add('immutability/defensively-copies-child-and-alignment-lists', (_) {
      final inlineChildren = <InlineNode>[TextNode('before')];
      final paragraph = ParagraphNode(inlineChildren);
      inlineChildren.add(TextNode('after'));

      final blockChildren = <BlockNode>[paragraph];
      final document = DocumentNode(blockChildren);
      blockChildren.clear();

      final align = <TableAlignment?>[TableAlignment.center, null];
      final table = TableNode(align: align, children: []);
      align[0] = TableAlignment.left;

      expect(paragraph.children).toHaveLength(1);
      _expectListEquals(document.children, [paragraph]);
      _expectListEquals(table.align, [TableAlignment.center, null]);
      expect(() => paragraph.children.add(TextNode('no')))
          .toThrow(UnsupportedError);
      expect(() => document.children.clear()).toThrow(UnsupportedError);
      expect(() => table.align.add(TableAlignment.right))
          .toThrow(UnsupportedError);
      return const Pass();
    })
    ..add('immutability/uses-structural-equality-and-stable-hash-codes', (_) {
      final left = DocumentNode([
        HeadingNode(2, [TextNode('Title')]),
        ParagraphNode([TextNode('Body'), const SoftBreakNode()]),
      ]);
      final right = DocumentNode([
        HeadingNode(2, [TextNode('Title')]),
        ParagraphNode([TextNode('Body'), const SoftBreakNode()]),
      ]);
      final different = DocumentNode([
        HeadingNode(3, [TextNode('Title')]),
      ]);

      expect(left == right).toBeTruthy();
      expect(left.hashCode).toBe(right.hashCode);
      expect(left == different).toBeFalsy();
      expect(TextNode('same') == TextNode('same')).toBeTruthy();
      expect(TextNode('same') == TextNode('different')).toBeFalsy();
      return const Pass();
    })
    ..add('immutability/applies-value-semantics-to-every-variant', (_) {
      final pairs = <(Node, Node)>[
        (DocumentNode([]), DocumentNode([])),
        (HeadingNode(2, []), HeadingNode(2, [])),
        (ParagraphNode([]), ParagraphNode([])),
        (
          const CodeBlockNode(language: 'dart', value: 'x\n'),
          const CodeBlockNode(language: 'dart', value: 'x\n'),
        ),
        (BlockquoteNode([]), BlockquoteNode([])),
        (
          ListNode(
            ordered: true,
            start: 3,
            tight: false,
            children: [],
          ),
          ListNode(
            ordered: true,
            start: 3,
            tight: false,
            children: [],
          ),
        ),
        (ListItemNode([]), ListItemNode([])),
        (
          TaskItemNode(checked: true, children: []),
          TaskItemNode(checked: true, children: []),
        ),
        (const ThematicBreakNode(), const ThematicBreakNode()),
        (
          const RawBlockNode(format: 'html', value: '<hr>'),
          const RawBlockNode(format: 'html', value: '<hr>'),
        ),
        (
          TableNode(align: [TableAlignment.right, null], children: []),
          TableNode(align: [TableAlignment.right, null], children: []),
        ),
        (
          TableRowNode(isHeader: true, children: []),
          TableRowNode(isHeader: true, children: []),
        ),
        (TableCellNode([]), TableCellNode([])),
        (const TextNode('text'), const TextNode('text')),
        (EmphasisNode([]), EmphasisNode([])),
        (StrongNode([]), StrongNode([])),
        (StrikethroughNode([]), StrikethroughNode([])),
        (const CodeSpanNode('code'), const CodeSpanNode('code')),
        (
          LinkNode(destination: '/', title: 'home', children: []),
          LinkNode(destination: '/', title: 'home', children: []),
        ),
        (
          const ImageNode(destination: 'x.png', title: null, alt: 'x'),
          const ImageNode(destination: 'x.png', title: null, alt: 'x'),
        ),
        (
          const AutolinkNode(destination: 'x@y.test', isEmail: true),
          const AutolinkNode(destination: 'x@y.test', isEmail: true),
        ),
        (
          const RawInlineNode(format: 'html', value: '<b>x</b>'),
          const RawInlineNode(format: 'html', value: '<b>x</b>'),
        ),
        (const HardBreakNode(), const HardBreakNode()),
        (const SoftBreakNode(), const SoftBreakNode()),
      ];

      expect(pairs.map((pair) => pair.$1.type).toSet()).toHaveLength(24);
      for (final (left, right) in pairs) {
        expect(left == right).toBeTruthy();
        expect(left.hashCode).toBe(right.hashCode);
      }
      return const Pass();
    })
    ..add('walks-a-nested-document-through-typed-containment', (_) {
      final document = DocumentNode([
        HeadingNode(1, [TextNode('Hello')]),
        BlockquoteNode([
          ListNode(
            ordered: false,
            start: null,
            tight: true,
            children: [
              ListItemNode([
                ParagraphNode([
                  TextNode('World'),
                  const SoftBreakNode(),
                  TextNode('!'),
                ]),
              ]),
            ],
          ),
        ]),
      ]);

      final texts = <String>[];
      _collectText(document, texts);
      expect(texts).toEqual(['Hello', 'World', '!']);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}

String _classify(Node node) => switch (node) {
      DocumentNode() => 'document',
      HeadingNode() => 'heading',
      ParagraphNode() => 'paragraph',
      CodeBlockNode() => 'code_block',
      BlockquoteNode() => 'blockquote',
      ListNode() => 'list',
      ListItemNode() => 'list_item',
      TaskItemNode() => 'task_item',
      ThematicBreakNode() => 'thematic_break',
      RawBlockNode() => 'raw_block',
      TableNode() => 'table',
      TableRowNode() => 'table_row',
      TableCellNode() => 'table_cell',
      TextNode() => 'text',
      EmphasisNode() => 'emphasis',
      StrongNode() => 'strong',
      StrikethroughNode() => 'strikethrough',
      CodeSpanNode() => 'code_span',
      LinkNode() => 'link',
      ImageNode() => 'image',
      AutolinkNode() => 'autolink',
      RawInlineNode() => 'raw_inline',
      HardBreakNode() => 'hard_break',
      SoftBreakNode() => 'soft_break',
    };

void _collectText(Node node, List<String> values) {
  switch (node) {
    case TextNode(:final value):
      values.add(value);
    case DocumentNode(:final children) ||
          BlockquoteNode(:final children) ||
          ListItemNode(:final children) ||
          TaskItemNode(:final children):
      for (final child in children) {
        _collectText(child, values);
      }
    case HeadingNode(:final children) ||
          ParagraphNode(:final children) ||
          EmphasisNode(:final children) ||
          StrongNode(:final children) ||
          StrikethroughNode(:final children) ||
          LinkNode(:final children) ||
          TableCellNode(:final children):
      for (final child in children) {
        _collectText(child, values);
      }
    case ListNode(:final children):
      for (final child in children) {
        _collectText(child, values);
      }
    case TableNode(:final children):
      for (final child in children) {
        _collectText(child, values);
      }
    case TableRowNode(:final children):
      for (final child in children) {
        _collectText(child, values);
      }
    case CodeBlockNode() ||
          ThematicBreakNode() ||
          RawBlockNode() ||
          CodeSpanNode() ||
          ImageNode() ||
          AutolinkNode() ||
          RawInlineNode() ||
          HardBreakNode() ||
          SoftBreakNode():
      return;
  }
}
