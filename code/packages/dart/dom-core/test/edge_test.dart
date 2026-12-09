/// Edge-case, contract, and boundary tests for `dom-core`.
library;

import 'package:coding_adventures_dom_core/dom_core.dart';
import 'package:test/test.dart';

void main() {
  group('debug spellings', () {
    test('empty document', () {
      expect(Document().toString(), 'Document { children: [] }');
    });

    test('full probe document is pinned bytewise', () {
      final document = Document();
      document.pushChild(
        Node.element('p', [
          const Attribute(name: 'class', value: 'intro'),
        ]),
      );
      document.pushChild(Node.text('a"b\\c\n\x01\u{a0}\u{2603}'));
      document.pushChild(Node.comment(''));
      document.pushChild(Node.namespacedElement('ns', 'q', []));
      document.pushChild(
        Node.documentType(
          const DocumentType(
            publicIdentifier: 'pub',
            forceQuirks: true,
          ),
        ),
      );
      expect(
        document.toString(),
        'Document { children: ['
        'Element(Element { namespace: None, name: "p", '
        'attributes: [Attribute { name: "class", value: "intro" }], '
        'children: [] }), '
        'Text(Text { data: "a\\"b\\\\c\\n\\u{1}\\u{a0}\u{2603}" }), '
        'Comment(Comment { data: "" }), '
        'Element(Element { namespace: Some("ns"), name: "q", '
        'attributes: [], children: [] }), '
        'DocumentType(DocumentType { name: None, '
        'public_identifier: Some("pub"), system_identifier: None, '
        'force_quirks: true })] }',
      );
    });

    test('doctype options render', () {
      expect(
        const DocumentType(
          name: 'html',
          publicIdentifier: '-//W3C//DTD//EN',
          systemIdentifier: 'about:legacy',
          forceQuirks: false,
        ).toString(),
        'DocumentType { name: Some("html"), '
        'public_identifier: Some("-//W3C//DTD//EN"), '
        'system_identifier: Some("about:legacy"), force_quirks: false }',
      );
      expect(
        const DocumentType(forceQuirks: false).toString(),
        'DocumentType { name: None, public_identifier: None, '
        'system_identifier: None, force_quirks: false }',
      );
    });

    test('escapes are pinned bytewise', () {
      expect(
        Node.text('t\r\t\x00\x07\x7f\u{a0}\u{2028}').toString(),
        'Text(Text { data: "t\\r\\t\\0\\u{7}\\u{7f}\\u{a0}\\u{2028}" })',
      );
      expect(
        Node.comment('mix\u{80}\u{10348}').toString(),
        'Comment(Comment { data: "mix\\u{80}\u{10348}" })',
      );
      expect(
        Node.processingInstruction('a', '\u{ad}\u{200b}\u{feff}').toString(),
        'ProcessingInstruction(ProcessingInstruction { target: "a", '
        'data: "\\u{ad}\\u{200b}\\u{feff}" })',
      );
    });

    test('nested elements render', () {
      final inner = Node.element('b', []);
      final outer = NodeElement(
        Element(name: 'div', children: [inner, Node.text('x')]),
      );
      expect(
        outer.toString(),
        'Element(Element { namespace: None, name: "div", attributes: [], '
        'children: [Element(Element { namespace: None, name: "b", '
        'attributes: [], children: [] }), Text(Text { data: "x" })] })',
      );
    });
  });

  group('attributes', () {
    test('first match wins', () {
      final el = Element(
        name: 'p',
        attributes: const [
          Attribute(name: 'a', value: 'first'),
          Attribute(name: 'b', value: 'other'),
          Attribute(name: 'a', value: 'second'),
        ],
      );
      expect(el.attribute('a'), 'first');
      expect(el.attribute('b'), 'other');
    });

    test('missing and empty', () {
      expect(Element(name: 'p').attribute('a'), isNull);
      expect(
        Element(
          name: 'p',
          attributes: const [Attribute(name: 'a', value: 'v')],
        ).attribute('z'),
        isNull,
      );
    });
  });

  group('children access', () {
    test('non-elements answer null', () {
      final nodes = [
        Node.documentType(const DocumentType(forceQuirks: false)),
        Node.text('t'),
        Node.comment('c'),
        Node.processingInstruction('t', 'd'),
      ];
      for (final node in nodes) {
        expect(node.children(), isNull);
        expect(node.childrenMut(), isNull);
      }
    });

    test('children is a live read-only view', () {
      final node = Node.element('div', []);
      final view = node.children()!;
      expect(view, isEmpty);
      // Read-only: mutation throws.
      expect(() => view.add(Node.text('x')), throwsUnsupportedError);
      // Live view, not a snapshot: element-side growth is visible.
      node.childrenMut()!.add(Node.text('y'));
      expect(view.length, 1);
    });

    test('childrenMut exposes the live list', () {
      final node = Node.element('div', []);
      final live = node.childrenMut()!;
      live.add(Node.text('z'));
      expect(
        node.toString(),
        'Element(Element { namespace: None, name: "div", attributes: [], '
        'children: [Text(Text { data: "z" })] })',
      );
    });
  });

  group('snapshot semantics', () {
    test('constructors copy caller lists', () {
      final attrs = [const Attribute(name: 'a', value: '1')];
      final kids = [Node.text('k')];
      final node = Node.element('p', attrs);
      final el = Element(name: 'e', attributes: attrs, children: kids);
      final doc = Document(children: kids);
      attrs.add(const Attribute(name: 'b', value: '2'));
      kids.add(Node.text('late'));
      expect((node as NodeElement).element.attributes.length, 1);
      expect(el.attributes.length, 1);
      expect(el.children.length, 1);
      expect(doc.children.length, 1);
    });
  });

  group('equality', () {
    test('Document equality and hash', () {
      expect(Document(), Document());
      expect(Document().hashCode, Document().hashCode);
      final a = Document(children: [Node.text('x')]);
      final b = Document(children: [Node.text('x')]);
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a, isNot(Document()));
      expect(a, isNot(Document(children: [Node.text('y')])));
      expect(
        a,
        isNot(Document(children: [Node.text('x'), Node.text('x')])),
      );
      expect(a == 'doc', isFalse);
    });

    test('Node equality across variants', () {
      expect(Node.text('a'), Node.text('a'));
      expect(Node.text('a').hashCode, Node.text('a').hashCode);
      expect(Node.text('a'), isNot(Node.text('b')));
      expect(Node.text('a'), isNot(Node.comment('a')));
      expect(Node.text('a'), isNot(Node.element('a', [])));
      expect(
        Node.comment('a'),
        isNot(Node.processingInstruction('a', 'a')),
      );
      expect(
        Node.documentType(const DocumentType(forceQuirks: true)),
        Node.documentType(const DocumentType(forceQuirks: true)),
      );
      expect(
        Node.documentType(const DocumentType(forceQuirks: true)),
        isNot(Node.documentType(const DocumentType(forceQuirks: false))),
      );
      expect(
        Node.processingInstruction('t', 'd'),
        Node.processingInstruction('t', 'd'),
      );
      expect(
        Node.processingInstruction('t', 'd').hashCode,
        Node.processingInstruction('t', 'd').hashCode,
      );
      expect(Node.text('a') == const Text(data: 'a'), isFalse);
    });

    test('Element equality and hash', () {
      final a = Element(
        namespace: 'ns',
        name: 'p',
        attributes: const [Attribute(name: 'c', value: 'v')],
        children: [Node.text('t')],
      );
      final b = Element(
        namespace: 'ns',
        name: 'p',
        attributes: const [Attribute(name: 'c', value: 'v')],
        children: [Node.text('t')],
      );
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      expect(a == Element(name: 'p'), isFalse);
      expect(a == Element(namespace: 'other', name: 'p'), isFalse);
      expect(
        a ==
            Element(
              namespace: 'ns',
              name: 'p',
              attributes: const [Attribute(name: 'c', value: 'w')],
            ),
        isFalse,
      );
      expect(
        a ==
            Element(
              namespace: 'ns',
              name: 'p',
              attributes: const [Attribute(name: 'c', value: 'v')],
              children: [Node.text('u')],
            ),
        isFalse,
      );
      expect(a == 'el', isFalse);
    });

    test('leaf equality and hash', () {
      expect(
        const Attribute(name: 'n', value: 'v'),
        const Attribute(name: 'n', value: 'v'),
      );
      expect(
        const Attribute(name: 'n', value: 'v').hashCode,
        const Attribute(name: 'n', value: 'v').hashCode,
      );
      expect(
        const Attribute(name: 'n', value: 'v') ==
            const Attribute(name: 'm', value: 'v'),
        isFalse,
      );
      expect(
        const Attribute(name: 'n', value: 'v') ==
            const Attribute(name: 'n', value: 'w'),
        isFalse,
      );
      expect(const Text(data: 'd'), const Text(data: 'd'));
      expect(const Text(data: 'd').hashCode, const Text(data: 'd').hashCode);
      expect(const Text(data: 'd') == const Text(data: 'e'), isFalse);
      expect(const Comment(data: 'd'), const Comment(data: 'd'));
      expect(
        const Comment(data: 'd').hashCode,
        const Comment(data: 'd').hashCode,
      );
      expect(const Comment(data: 'd') == const Comment(data: 'e'), isFalse);
      expect(
        const ProcessingInstruction(target: 't', data: 'd'),
        const ProcessingInstruction(target: 't', data: 'd'),
      );
      expect(
        const ProcessingInstruction(target: 't', data: 'd') ==
            const ProcessingInstruction(target: 'u', data: 'd'),
        isFalse,
      );
      expect(
        const ProcessingInstruction(target: 't', data: 'd') ==
            const ProcessingInstruction(target: 't', data: 'e'),
        isFalse,
      );
      expect(
        const DocumentType(name: 'n', forceQuirks: false),
        const DocumentType(name: 'n', forceQuirks: false),
      );
      expect(
        const DocumentType(name: 'n', forceQuirks: false).hashCode,
        const DocumentType(name: 'n', forceQuirks: false).hashCode,
      );
      expect(
        const DocumentType(name: 'n', forceQuirks: false) ==
            const DocumentType(
              name: 'n',
              publicIdentifier: 'p',
              forceQuirks: false,
            ),
        isFalse,
      );
      expect(
        const DocumentType(name: 'n', forceQuirks: false) ==
            const DocumentType(
              name: 'n',
              systemIdentifier: 's',
              forceQuirks: false,
            ),
        isFalse,
      );
    });
  });

  group('sealed exhaustiveness', () {
    test('switch covers every node variant', () {
      String render(Node n) => switch (n) {
            NodeDocumentType() => 'doctype',
            NodeElement() => 'element',
            NodeText() => 'text',
            NodeComment() => 'comment',
            NodeProcessingInstruction() => 'pi',
          };
      expect(
        render(Node.documentType(const DocumentType(forceQuirks: false))),
        'doctype',
      );
      expect(render(Node.element('a', [])), 'element');
      expect(render(Node.text('t')), 'text');
      expect(render(Node.comment('c')), 'comment');
      expect(render(Node.processingInstruction('t', 'd')), 'pi');
    });
  });
}
