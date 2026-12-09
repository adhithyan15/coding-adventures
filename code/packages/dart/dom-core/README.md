# coding_adventures_dom_core

A Dart port of the `dom-core` Rust crate: a small DOM tree
model for Venture browser packages. It preserves HTML element
names, attributes, comments, processing instructions, and
doctypes so browser-facing packages can later layer CSS,
layout, and scripting semantics on top.

```dart
import 'package:coding_adventures_dom_core/dom_core.dart';

final document = Document();
document.pushChild(
  Node.element('p', [const Attribute(name: 'class', value: 'intro')]),
);
document.pushChild(Node.text('hello'));

final first = document.children[0] as NodeElement;
final cls = first.element.attribute('class');
```

`Node.children` returns an unmodifiable view for elements
(null otherwise); `Node.childrenMut` returns the live list.
Constructors copy caller lists, matching the reference move
semantics.
