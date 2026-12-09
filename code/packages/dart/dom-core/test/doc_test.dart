/// Documentation tests for `coding_adventures_dom_core`: the
/// README snippet, exactly as written.
library;

import 'package:coding_adventures_dom_core/dom_core.dart';
import 'package:test/test.dart';

void main() {
  group('docs', () {
    test('readme snippet', () {
      final document = Document();
      document.pushChild(
        Node.element('p', [const Attribute(name: 'class', value: 'intro')]),
      );
      document.pushChild(Node.text('hello'));

      final first = document.children[0] as NodeElement;
      final cls = first.element.attribute('class');
      expect(document.children.length, 2);
      expect(cls, 'intro');
    });
  });
}
