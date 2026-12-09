/// Behavioral mirror of the Rust `dom-core` test suite: the
/// single `#[test]` in the `#[cfg(test)]` module of `src/lib.rs`.
library;

import 'package:coding_adventures_dom_core/dom_core.dart';
import 'package:test/test.dart';

void main() {
  group('mirrors', () {
    test('document can hold browser facing node types', () {
      final document = Document();
      document.pushChild(
        Node.element('p', [
          const Attribute(name: 'class', value: 'intro'),
        ]),
      );
      document.pushChild(Node.text('hello'));
      document.pushChild(Node.comment('note'));
      document.pushChild(
        Node.processingInstruction('xml-model', 'href="schema.rng"'),
      );

      expect(document.children.length, 4);
      final first = document.children[0];
      expect(first, isA<NodeElement>());
      final element = (first as NodeElement).element;
      expect(element.name, 'p');
      expect(element.attribute('class'), 'intro');
      expect(
        document.children[3],
        NodeProcessingInstruction(
          const ProcessingInstruction(
            target: 'xml-model',
            data: 'href="schema.rng"',
          ),
        ),
      );
    });
  });
}
