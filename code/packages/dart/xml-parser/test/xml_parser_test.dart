/// Port of the reference `rust/xml-parser` lib test suite (all 50
/// tests) plus nullable-twin tests.
library;

import 'package:coding_adventures_xml_parser/xml_parser.dart';
import 'package:test/test.dart';

// The OPC content-types namespace, used by [Content_Types].xml.
const String ctNs =
    'http://schemas.openxmlformats.org/package/2006/content-types';

void main() {
  group('reference suite', () {
    test('simple element', () {
      final doc = parseXml('<p>text</p>');
      expect(doc.root.localName, equals('p'));
      expect(doc.root.namespaceUri, isNull);
      expect(doc.root.textContent(), equals('text'));
      expect(doc.root.attributes, isEmpty);
    });

    test('self closing element', () {
      final doc = parseXml('<br/>');
      expect(doc.root.localName, equals('br'));
      expect(doc.root.children, isEmpty);
    });

    test('self closing with space and attr', () {
      final doc = parseXml('<img src="a.png" />');
      expect(doc.root.localName, equals('img'));
      expect(doc.root.getAttr(null, 'src'), equals('a.png'));
      expect(doc.root.children, isEmpty);
    });

    test('explicit empty element', () {
      final doc = parseXml('<div></div>');
      expect(doc.root.localName, equals('div'));
      expect(doc.root.children, isEmpty);
      expect(doc.root.textContent(), equals(''));
    });

    test('double quoted attribute', () {
      final doc = parseXml('<a href="url">x</a>');
      expect(doc.root.getAttr(null, 'href'), equals('url'));
    });

    test('single quoted attribute', () {
      final doc = parseXml("<a href='url'>x</a>");
      expect(doc.root.getAttr(null, 'href'), equals('url'));
    });

    test('multiple attributes order', () {
      final doc = parseXml('<a href="u" target="_blank" rel="x"/>');
      final names = [for (final a in doc.root.attributes) a.localName];
      expect(names, equals(['href', 'target', 'rel']));
      expect(doc.root.getAttr(null, 'target'), equals('_blank'));
    });

    test('missing attribute is none', () {
      final doc = parseXml('<a/>');
      expect(doc.root.getAttr(null, 'nope'), isNull);
    });

    test('nested elements', () {
      final doc = parseXml('<a><b><c>deep</c></b></a>');
      final b = doc.root.getChild(null, 'b')!;
      final c = b.getChild(null, 'c')!;
      expect(c.textContent(), equals('deep'));
      // text_content aggregates descendants:
      expect(doc.root.textContent(), equals('deep'));
    });

    test('mixed content', () {
      final doc = parseXml('<p>Hello <b>world</b>!</p>');
      // Children: Text("Hello "), Element(b), Text("!")
      expect(doc.root.children.length, equals(3));
      expect(doc.root.children[0], equals(const TextNode('Hello ')));
      expect(doc.root.children[1], isA<ElementNode>());
      expect(doc.root.children[2], equals(const TextNode('!')));
      expect(doc.root.textContent(), equals('Hello world!'));
      // get_child must skip the Text children and find the element `b`.
      expect(doc.root.getChild(null, 'b'), isNotNull);
      expect(doc.root.getChild(null, 'missing'), isNull);
    });

    test('many fragments merge into one text node', () {
      // 2000 entity references merge into a single TextNode with the
      // concatenated value (and the merge is linear-time by
      // construction — StringBuffer, not per-fragment `+`).
      final doc = parseXml('<p>${'&amp;' * 2000}</p>');
      expect(doc.root.children.length, equals(1));
      final text = doc.root.children.single as TextNode;
      expect(text.text, equals('&' * 2000));
    });

    test('get children repeated', () {
      final doc = parseXml('<list><item>a</item><item>b</item><other/></list>');
      final items = doc.root.getChildren(null, 'item');
      expect(items.length, equals(2));
      expect(items[0].textContent(), equals('a'));
      expect(items[1].textContent(), equals('b'));
      expect(doc.root.getChildren(null, 'item').length, equals(2));
    });

    test('default namespace applies to element', () {
      final doc =
          parseXml('<root xmlns="http://example.com/ns"><child/></root>');
      expect(doc.root.namespaceUri, equals('http://example.com/ns'));
      // The default namespace is inherited by unprefixed child elements.
      final child = doc.root.children.whereType<ElementNode>().single.element;
      expect(child.namespaceUri, equals('http://example.com/ns'));
    });

    test('prefixed element and attribute resolve', () {
      const src =
          '<w:document xmlns:w="http://word/ns" w:id="7" plain="p"><w:body/></w:document>';
      final doc = parseXml(src);
      expect(doc.root.namespaceUri, equals('http://word/ns'));
      expect(doc.root.localName, equals('document'));
      // Prefixed attribute resolves to the URI.
      expect(doc.root.getAttr('http://word/ns', 'id'), equals('7'));
      // Unprefixed attribute is in NO namespace, even though the
      // element is in a namespace.
      expect(doc.root.getAttr(null, 'plain'), equals('p'));
      expect(doc.root.getAttr('http://word/ns', 'plain'), isNull);
      // Prefixed child resolves too.
      final body = doc.root.getChild('http://word/ns', 'body')!;
      expect(body.localName, equals('body'));
    });

    test('unprefixed attr not in default namespace', () {
      final doc = parseXml('<r xmlns="http://d/ns" a="1"/>');
      expect(doc.root.getAttr(null, 'a'), equals('1'));
      expect(doc.root.getAttr('http://d/ns', 'a'), isNull);
    });

    test('nested namespace scoping and shadowing', () {
      const src =
          '<a xmlns:p="uri1"><p:b><c xmlns:p="uri2"><p:d/></c></p:b></a>';
      final doc = parseXml(src);
      final b = doc.root.getChild('uri1', 'b')!;
      final c = b.getChild(null, 'c')!;
      // Inner redefinition shadows the outer binding for prefix p.
      final d = c.getChild('uri2', 'd')!;
      expect(d.localName, equals('d'));
      expect(c.getChild('uri1', 'd'), isNull);
    });

    test('namespace uri is case sensitive', () {
      final doc = parseXml('<r xmlns="http://Example.com/NS"/>');
      expect(doc.root.namespaceUri, equals('http://Example.com/NS'));
      expect(doc.root.namespaceUri == 'http://example.com/ns', isFalse);
    });

    test('unbound prefix is error', () {
      try {
        parseXml('<x:y/>');
        fail('must not parse');
      } on XmlParseError catch (e) {
        expect(e.message, contains('unbound namespace prefix'));
      }
      expect(tryParseXml('<x:y/>'), isNull);
    });

    test('reserved xml prefix', () {
      final doc = parseXml('<r xml:lang="en"/>');
      expect(doc.root.getAttr(xmlNamespace, 'lang'), equals('en'));
    });

    test('default namespace undeclared on child', () {
      // xmlns="" on a child removes the default namespace for that
      // subtree.
      const src = '<a xmlns="U"><b xmlns=""><c/></b></a>';
      final doc = parseXml(src);
      expect(doc.root.namespaceUri, equals('U'));
      final b = doc.root.getChild(null, 'b')!;
      expect(b.namespaceUri, isNull);
      expect(b.getChild(null, 'c'), isNotNull);
    });

    test('malformed xmlns declaration is error', () {
      try {
        parseXml('<r xmlns:="u"/>');
        fail('must not parse');
      } on XmlParseError catch (e) {
        expect(e.message, contains('malformed namespace declaration'));
      }
      expect(tryParseXml('<r xmlns:="u"/>'), isNull);
    });

    test('xmlns declaration not stored as attribute', () {
      // The xmlns declaration is consumed, not surfaced as an attribute.
      final doc = parseXml('<r xmlns:w="u" w:a="1"/>');
      expect(doc.root.attributes.length, equals(1));
      expect(doc.root.attributes[0].localName, equals('a'));
    });

    test('entities in text', () {
      // Note: the xml-lexer skips whitespace that sits *between*
      // tokens in the default group, so the space immediately
      // following an entity reference is consumed by the lexer (a
      // known lexer-layer limitation, documented in the README). The
      // parser faithfully decodes and concatenates whatever TEXT /
      // ENTITY_REF tokens it is handed.
      final doc = parseXml('<p>a &amp; b &lt; c &gt; d</p>');
      expect(doc.root.textContent(), equals('a &b <c >d'));
    });

    test('entity adjacent to text without spaces', () {
      // With no surrounding whitespace the lexer keeps every
      // character, so decoding is exact.
      final doc = parseXml('<p>x&amp;y&lt;z</p>');
      expect(doc.root.textContent(), equals('x&y<z'));
    });

    test('apos and quot entities', () {
      final doc = parseXml('<p>&apos;q&quot;</p>');
      expect(doc.root.textContent(), equals('\'q"'));
    });

    test('entities in attribute', () {
      final doc = parseXml('<a t="x &amp; y &lt; z"/>');
      expect(doc.root.getAttr(null, 't'), equals('x & y < z'));
    });

    test('decimal char ref', () {
      final doc = parseXml('<p>&#65;&#66;</p>');
      expect(doc.root.textContent(), equals('AB'));
    });

    test('hex char ref', () {
      final doc = parseXml('<p>&#x41;&#x2764;</p>');
      expect(doc.root.textContent(), equals('A❤'));
    });

    test('char ref in attribute', () {
      final doc = parseXml('<a t="&#72;i"/>');
      expect(doc.root.getAttr(null, 't'), equals('Hi'));
    });

    test('unknown entity is error', () {
      try {
        parseXml('<p>&bogus;</p>');
        fail('must not parse');
      } on XmlParseError catch (e) {
        expect(e.message, contains('unknown entity'));
      }
      expect(tryParseXml('<p>&bogus;</p>'), isNull);
    });

    test('bare ampersand is error', () {
      // A stray `&` that starts no valid reference is rejected by
      // the lexer. `parseXml` surfaces that as an `XmlParseError`
      // (with position) rather than panicking.
      try {
        parseXml('<p>a &amp b</p>');
        fail('must not parse');
      } on XmlParseError catch (e) {
        expect(e.message, isNotEmpty);
        expect(e.line, isNotNull);
      }
      expect(tryParseXml('<p>a &amp b</p>'), isNull);
    });

    test('cdata verbatim', () {
      final doc = parseXml('<p><![CDATA[x < y & z]]></p>');
      expect(doc.root.children.length, equals(1));
      expect(doc.root.children[0], equals(const CDataNode('x < y & z')));
      // text_content includes CDATA.
      expect(doc.root.textContent(), equals('x < y & z'));
    });

    test('empty cdata', () {
      final doc = parseXml('<p><![CDATA[]]></p>');
      expect(doc.root.children[0], equals(const CDataNode('')));
    });

    test('comment node', () {
      final doc = parseXml('<p><!-- hi --></p>');
      expect(doc.root.children[0], equals(const CommentNode(' hi ')));
      // Comments contribute nothing to text_content.
      expect(doc.root.textContent(), equals(''));
    });

    test('empty comment', () {
      final doc = parseXml('<p><!----></p>');
      expect(doc.root.children[0], equals(const CommentNode('')));
    });

    test('leading comment before root', () {
      final doc = parseXml('<!-- header --><root/>');
      expect(doc.root.localName, equals('root'));
    });

    test('xml declaration version and encoding', () {
      final doc = parseXml('<?xml version="1.0" encoding="UTF-8"?><root/>');
      expect(doc.version, equals('1.0'));
      expect(doc.encoding, equals('UTF-8'));
      expect(doc.root.localName, equals('root'));
    });

    test('xml declaration version only', () {
      final doc = parseXml('<?xml version="1.0"?><root/>');
      expect(doc.version, equals('1.0'));
      expect(doc.encoding, isNull);
    });

    test('processing instruction node', () {
      final doc = parseXml(
          '<root><?xml-stylesheet type="text/xsl" href="a.xsl"?></root>');
      final pi = doc.root.children[0];
      expect(pi, isA<ProcessingInstructionNode>());
      expect(
          (pi as ProcessingInstructionNode).target, equals('xml-stylesheet'));
      expect(pi.text, contains('text/xsl'));
    });

    test('whitespace between tags is skipped', () {
      final doc = parseXml('<a>  <b/>  <c/>  </a>');
      // Whitespace-only text between elements is consumed by the
      // lexer's skip pattern, so only the two child elements remain.
      final elems = [
        for (final c in doc.root.children)
          if (c is ElementNode) c
      ];
      expect(elems.length, equals(2));
    });

    test('significant whitespace in text preserved', () {
      final doc = parseXml('<p>a  b</p>');
      expect(doc.root.textContent(), equals('a  b'));
    });

    test('pretty printed document', () {
      const src = '<root>\n  <child>hi</child>\n</root>';
      final doc = parseXml(src);
      final child = doc.root.getChild(null, 'child')!;
      expect(child.textContent(), equals('hi'));
    });

    test('mismatched tags is error', () {
      try {
        parseXml('<a></b>');
        fail('must not parse');
      } on XmlParseError catch (e) {
        // Either the grammar fails to consume, or the AST builder
        // reports the mismatch; both are acceptable failures.
        expect(e.message, isNotEmpty);
      }
      expect(tryParseXml('<a></b>'), isNull);
    });

    test('prefixed mismatch detected by builder', () {
      // Structurally valid (both are TAG_NAME tokens) but names differ.
      try {
        parseXml('<a>x</bb>');
        fail('must not parse');
      } on XmlParseError catch (e) {
        expect(e.message, contains('mismatched tags'));
      }
      expect(tryParseXml('<a>x</bb>'), isNull);
    });

    test('unclosed element is error', () {
      try {
        parseXml('<a>text');
        fail('must not parse');
      } on XmlParseError catch (e) {
        expect(e.message, isNotEmpty);
      }
      expect(tryParseXml('<a>text'), isNull);
    });

    test('empty input is error', () {
      try {
        parseXml('');
        fail('must not parse');
      } on XmlParseError catch (e) {
        expect(e.message, isNotEmpty);
      }
      expect(tryParseXml(''), isNull);
    });

    test('parse error display', () {
      const err = XmlParseError(message: 'boom', line: 3, column: 5);
      expect(err.toString(), equals('boom (line 3, column 5)'));
      const err2 = XmlParseError(message: 'x');
      expect(err2.toString(), equals('x'));
      const err3 = XmlParseError(message: 'y', line: 2);
      expect(err3.toString(), equals('y (line 2)'));
    });

    test('create xml parser factory', () {
      final ast = createXmlParser('<r/>').parse();
      expect(ast.ruleName, equals('document'));
    });

    test('content types document', () {
      final src = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n'
          '<Types xmlns="$ctNs">\n'
          '  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>\n'
          '  <Default Extension="xml" ContentType="application/xml"/>\n'
          '  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>\n'
          '</Types>';
      final doc = parseXml(src);

      expect(doc.version, equals('1.0'));
      expect(doc.encoding, equals('UTF-8'));

      // Root <Types> is in the content-types namespace.
      expect(doc.root.localName, equals('Types'));
      expect(doc.root.namespaceUri, equals(ctNs));

      // Two <Default> children (in the default namespace).
      final defaults = doc.root.getChildren(ctNs, 'Default');
      expect(defaults.length, equals(2));
      expect(defaults[0].getAttr(null, 'Extension'), equals('rels'));

      // The <Override> — attributes are unprefixed, so live in NO
      // namespace.
      final overrideEl = doc.root.getChild(ctNs, 'Override')!;
      expect(
          overrideEl.getAttr(null, 'PartName'), equals('/word/document.xml'));
      expect(
          overrideEl
              .getAttr(null, 'ContentType')!
              .contains('wordprocessingml.document.main+xml'),
          isTrue);
    });

    test('rels document', () {
      // A simplified .rels part in the OPC relationships namespace.
      const relNs =
          'http://schemas.openxmlformats.org/package/2006/relationships';
      final src = '<?xml version="1.0" encoding="UTF-8"?>\n'
          '<Relationships xmlns="$relNs">\n'
          '  <Relationship Id="rId1" Type="http://.../officeDocument" Target="word/document.xml"/>\n'
          '</Relationships>';
      final doc = parseXml(src);
      expect(doc.root.localName, equals('Relationships'));
      final rel = doc.root.getChild(relNs, 'Relationship')!;
      expect(rel.getAttr(null, 'Id'), equals('rId1'));
      expect(rel.getAttr(null, 'Target'), equals('word/document.xml'));
    });

    test('value semantics across the AST', () {
      final a = parseXml('<r a="1"><b>x</b></r>');
      final b = parseXml('<r a="1"><b>x</b></r>');
      final c = parseXml('<r a="2"><b>x</b></r>');
      final d = parseXml('<r/>');
      // Documents compare by value.
      expect(a, equals(b));
      expect(a.hashCode, equals(b.hashCode));
      expect(a == c, isFalse);
      expect(a == 'x', isFalse);
      expect(a.toString(), contains('XmlDocument'));
      // Elements compare by value, including attributes/children.
      expect(a.root, equals(b.root));
      expect(a.root.hashCode, equals(b.root.hashCode));
      expect(a.root == c.root, isFalse);
      expect(a.root == d.root, isFalse);
      expect(a.root == a.root.attributes, isFalse);
      expect(a.root.toString(), contains('XmlElement'));
      // Attributes compare by value.
      final attr = a.root.attributes.single;
      expect(attr, equals(b.root.attributes.single));
      expect(attr.hashCode, equals(b.root.attributes.single.hashCode));
      expect(attr == c.root.attributes.single, isFalse);
      expect(attr == 'x', isFalse);
      expect(attr.toString(), contains('XmlAttribute'));
    });

    test('node value semantics', () {
      const t1 = TextNode('x');
      const t2 = TextNode('x');
      const t3 = TextNode('y');
      expect(t1, equals(t2));
      expect(t1.hashCode, equals(t2.hashCode));
      expect(t1 == t3, isFalse);
      expect(t1 == 'x', isFalse);
      expect(t1.toString(), contains('TextNode'));

      const c1 = CDataNode('x');
      const c2 = CDataNode('x');
      const c3 = CDataNode('y');
      expect(c1, equals(c2));
      expect(c1.hashCode, equals(c2.hashCode));
      expect(c1 == c3, isFalse);
      expect(c1 == t1, isFalse);
      expect(c1.toString(), contains('CDataNode'));

      const m1 = CommentNode('x');
      const m2 = CommentNode('x');
      const m3 = CommentNode('y');
      expect(m1, equals(m2));
      expect(m1.hashCode, equals(m2.hashCode));
      expect(m1 == m3, isFalse);
      expect(m1 == t1, isFalse);
      expect(m1.toString(), contains('CommentNode'));

      const p1 = ProcessingInstructionNode('t', 'x');
      const p2 = ProcessingInstructionNode('t', 'x');
      const p3 = ProcessingInstructionNode('t', 'y');
      const p4 = ProcessingInstructionNode('u', 'x');
      expect(p1, equals(p2));
      expect(p1.hashCode, equals(p2.hashCode));
      expect(p1 == p3, isFalse);
      expect(p1 == p4, isFalse);
      expect(p1 == t1, isFalse);
      expect(p1.toString(), contains('ProcessingInstructionNode'));

      final e1 = ElementNode(parseXml('<a/>').root);
      final e2 = ElementNode(parseXml('<a/>').root);
      final e3 = ElementNode(parseXml('<b/>').root);
      expect(e1, equals(e2));
      expect(e1.hashCode, equals(e2.hashCode));
      expect(e1 == e3, isFalse);
      expect(e1 == t1, isFalse);
      expect(e1.toString(), contains('ElementNode'));
    });

    test('error value semantics', () {
      const e1 = XmlParseError(message: 'm', line: 1, column: 2);
      const e2 = XmlParseError(message: 'm', line: 1, column: 2);
      const e3 = XmlParseError(message: 'n', line: 1, column: 2);
      expect(e1, equals(e2));
      expect(e1.hashCode, equals(e2.hashCode));
      expect(e1 == e3, isFalse);
      expect(e1 == 'm', isFalse);
    });

    test('deeply nested input errors instead of overflowing', () {
      // A hostile document can nest elements without bound. With the
      // cap enabled at the entry points, over-deep input must return
      // a normal error. 20000 levels is far past both the 128-level
      // cap and any real document.
      const depth = 20000;
      final src = '${'<a>' * depth}${'</a>' * depth}';
      try {
        parseXml(src);
        fail('must not parse');
      } on XmlParseError {
        // Expected: a normal error, not a stack overflow.
      }
      expect(tryParseXml(src), isNull);
    });
  });
}
