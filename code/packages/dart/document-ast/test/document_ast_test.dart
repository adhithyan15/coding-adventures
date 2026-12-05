import 'dart:io';

import 'package:coding_adventures_document_ast/document_ast.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('block_nodes/core_te00_document_structure', (ctx) {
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
    ..add('block_nodes/heading_levels_and_validation', (ctx) {
      for (var level = 1; level <= 6; level++) {
        expect(HeadingNode(level, []).level).toBe(level);
      }
      _expectThrows<ArgumentError>(() => HeadingNode(0, []));
      _expectThrows<ArgumentError>(() => HeadingNode(7, []));
      return const Pass();
    })
    ..add('block_nodes/literal_quotation_and_raw_blocks', (ctx) {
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
    ..add('block_nodes/regular_and_task_list_items', (ctx) {
      final regular = ListItemNode([
        ParagraphNode([TextNode('first')]),
      ]);
      final task = TaskItemNode(
        checked: true,
        children: [
          ParagraphNode([TextNode('ship it')]),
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
    ..add('block_nodes/stabilized_table_model', (ctx) {
      final header = TableRowNode(
        isHeader: true,
        children: [
          TableCellNode([TextNode('Name')]),
        ],
      );
      final body = TableRowNode(
        isHeader: false,
        children: [
          TableCellNode([
            StrongNode([TextNode('Ada')]),
          ]),
        ],
      );
      final table = TableNode(
        align: [TableAlignment.left],
        children: [header, body],
      );

      expect(table.type).toBe('table');
      expect(table.align).toHaveLength(1);
      expect(table.align[0]).toBe(TableAlignment.left);
      expect(table.children).toHaveLength(2);
      expect(table.children.first.type).toBe('table_row');
      expect(table.children.first.isHeader).toBeTruthy();
      expect(table.children.first.children.first.type).toBe('table_cell');
      expect(
        table.children.last.children.first.children.first.type,
      ).toBe('strong');
      expect(TableAlignment.values.map((value) => value.name).toList()).toEqual(
        ['left', 'right', 'center'],
      );
      return const Pass();
    })
    ..add('inline_nodes/text_and_nested_formatting', (ctx) {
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
    ..add('inline_nodes/resolved_links_images_and_autolinks', (ctx) {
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
    ..add('inline_nodes/raw_content_and_break_leaves', (ctx) {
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
    ..add('sealed_discriminators/every_block_node_discriminator', (ctx) {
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
    ..add('sealed_discriminators/every_inline_node_discriminator', (ctx) {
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
    ..add(
      'immutability_and_value_semantics/defensively_copies_child_and_alignment_lists',
      (ctx) {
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
        expect(document.children).toHaveLength(1);
        expect(document.children[0] == paragraph).toBeTruthy();
        expect(table.align).toHaveLength(2);
        expect(table.align[0]).toBe(TableAlignment.center);
        expect(table.align[1]).toBeNull();
        _expectThrows<UnsupportedError>(
          () => paragraph.children.add(TextNode('no')),
        );
        _expectThrows<UnsupportedError>(() => document.children.clear());
        _expectThrows<UnsupportedError>(
          () => table.align.add(TableAlignment.right),
        );
        return const Pass();
      },
    )
    ..add(
      'immutability_and_value_semantics/structural_equality_and_stable_hash_codes',
      (ctx) {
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
      },
    )
    ..add(
      'immutability_and_value_semantics/value_semantics_for_every_stabilized_node_variant',
      (ctx) {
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
      },
    )
    ..add('walk/walks_nested_document_through_typed_containment', (ctx) {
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
