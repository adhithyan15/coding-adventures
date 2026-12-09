library;

// SPDX-License-Identifier: Apache-2.0
//
// Small DOM tree model for Venture browser packages.
//
// This package is intentionally lower-level than `document-ast`:
// it preserves HTML element names, attributes, comments,
// processing instructions, and doctypes so browser-facing
// packages can later layer CSS, layout, and scripting semantics
// on top.
//
// Fidelity notes: [Document.children] and [Element.children]
// are live growable lists (the reference owns `Vec`s with
// `&mut` access). [Node.children] returns an unmodifiable view
// (the reference lends a shared slice); [Node.childrenMut]
// returns the live list (the reference lends `&mut`). Debug
// spellings mirror the derived `Debug`s bytewise (probed),
// including `Some`/`None`, `[...]` vectors, and `{:?}` string
// escapes. The escape table shares lane 46's documented
// boundary: unassigned (Cn) scalars print raw here while Rust
// escapes them.

import 'dart:collection';

bool _listEquals<T>(List<T> a, List<T> b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

/// A parsed DOM document.
final class Document {
  // Copies: the reference moves the vector, so later caller
  // mutations cannot affect the document.
  Document({List<Node>? children}) : children = List.of(children ?? <Node>[]);

  /// The top-level nodes.
  final List<Node> children;

  void pushChild(Node node) {
    children.add(node);
  }

  @override
  bool operator ==(Object other) =>
      other is Document && _listEquals(other.children, children);

  @override
  int get hashCode => Object.hashAll(children);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'Document { children: [${children.map((c) => c.toString()).join(', ')}] }';
}

/// A DOM node.
sealed class Node {
  const Node._();

  /// A document type declaration node.
  factory Node.documentType(DocumentType doctype) => NodeDocumentType(doctype);

  /// An element node.
  factory Node.element(String name, List<Attribute> attributes) => NodeElement(
        Element(
          namespace: null,
          name: name,
          attributes: List.of(attributes),
          children: [],
        ),
      );

  /// An element node with a namespace.
  factory Node.namespacedElement(
    String namespace,
    String name,
    List<Attribute> attributes,
  ) =>
      NodeElement(
        Element(
          namespace: namespace,
          name: name,
          attributes: List.of(attributes),
          children: [],
        ),
      );

  /// A text node.
  factory Node.text(String data) => NodeText(Text(data: data));

  /// A comment node.
  factory Node.comment(String data) => NodeComment(Comment(data: data));

  /// A processing instruction node.
  factory Node.processingInstruction(String target, String data) =>
      NodeProcessingInstruction(
        ProcessingInstruction(target: target, data: data),
      );

  /// The child nodes for elements (an unmodifiable view), else null.
  List<Node>? children();

  /// The live child list for elements, else null.
  List<Node>? childrenMut();
}

/// A document type declaration node.
final class NodeDocumentType extends Node {
  const NodeDocumentType(this.doctype) : super._();

  /// The declaration.
  final DocumentType doctype;

  @override
  List<Node>? children() => null;

  @override
  List<Node>? childrenMut() => null;

  @override
  bool operator ==(Object other) =>
      other is NodeDocumentType && other.doctype == doctype;

  @override
  int get hashCode => doctype.hashCode;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'DocumentType(${doctype.toString()})';
}

/// An element node.
final class NodeElement extends Node {
  const NodeElement(this.element) : super._();

  /// The element.
  final Element element;

  @override
  List<Node>? children() => UnmodifiableListView(element.children);

  @override
  List<Node>? childrenMut() => element.children;

  @override
  bool operator ==(Object other) =>
      other is NodeElement && other.element == element;

  @override
  int get hashCode => element.hashCode;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Element(${element.toString()})';
}

/// A text node.
final class NodeText extends Node {
  const NodeText(this.text) : super._();

  /// The text.
  final Text text;

  @override
  List<Node>? children() => null;

  @override
  List<Node>? childrenMut() => null;

  @override
  bool operator ==(Object other) => other is NodeText && other.text == text;

  @override
  int get hashCode => text.hashCode;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Text(${text.toString()})';
}

/// A comment node.
final class NodeComment extends Node {
  const NodeComment(this.comment) : super._();

  /// The comment.
  final Comment comment;

  @override
  List<Node>? children() => null;

  @override
  List<Node>? childrenMut() => null;

  @override
  bool operator ==(Object other) =>
      other is NodeComment && other.comment == comment;

  @override
  int get hashCode => comment.hashCode;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Comment(${comment.toString()})';
}

/// A processing instruction node.
final class NodeProcessingInstruction extends Node {
  const NodeProcessingInstruction(this.instruction) : super._();

  /// The instruction.
  final ProcessingInstruction instruction;

  @override
  List<Node>? children() => null;

  @override
  List<Node>? childrenMut() => null;

  @override
  bool operator ==(Object other) =>
      other is NodeProcessingInstruction && other.instruction == instruction;

  @override
  int get hashCode => instruction.hashCode;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'ProcessingInstruction(${instruction.toString()})';
}

/// A document type declaration.
final class DocumentType {
  const DocumentType({
    this.name,
    this.publicIdentifier,
    this.systemIdentifier,
    required this.forceQuirks,
  });

  /// The root element name, if given.
  final String? name;

  /// The public identifier, if given.
  final String? publicIdentifier;

  /// The system identifier, if given.
  final String? systemIdentifier;

  /// Whether quirks mode is forced.
  final bool forceQuirks;

  @override
  bool operator ==(Object other) =>
      other is DocumentType &&
      other.name == name &&
      other.publicIdentifier == publicIdentifier &&
      other.systemIdentifier == systemIdentifier &&
      other.forceQuirks == forceQuirks;

  @override
  int get hashCode =>
      Object.hash(name, publicIdentifier, systemIdentifier, forceQuirks);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'DocumentType { name: ${_o(name)}, '
      'public_identifier: ${_o(publicIdentifier)}, '
      'system_identifier: ${_o(systemIdentifier)}, '
      'force_quirks: $forceQuirks }';
}

/// An element node.
final class Element {
  // Copies: the reference moves the vectors, so later caller
  // mutations cannot affect the element.
  Element({
    this.namespace,
    required this.name,
    List<Attribute>? attributes,
    List<Node>? children,
  })  : attributes = List.of(attributes ?? <Attribute>[]),
        children = List.of(children ?? <Node>[]);

  /// The namespace, if any.
  final String? namespace;

  /// The element name.
  final String name;

  /// The attributes in document order.
  final List<Attribute> attributes;

  /// The child nodes.
  final List<Node> children;

  /// The value of the first attribute named [name], else null.
  String? attribute(String name) {
    for (final attribute in attributes) {
      if (attribute.name == name) {
        return attribute.value;
      }
    }
    return null;
  }

  @override
  bool operator ==(Object other) =>
      other is Element &&
      other.namespace == namespace &&
      other.name == name &&
      _listEquals(other.attributes, attributes) &&
      _listEquals(other.children, children);

  @override
  int get hashCode => Object.hash(
        namespace,
        name,
        Object.hashAll(attributes),
        Object.hashAll(children),
      );

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'Element { namespace: ${_o(namespace)}, name: ${_q(name)}, '
      'attributes: [${attributes.map((a) => a.toString()).join(', ')}], '
      'children: [${children.map((c) => c.toString()).join(', ')}] }';
}

/// An element attribute.
final class Attribute {
  const Attribute({required this.name, required this.value});

  /// The attribute name.
  final String name;

  /// The attribute value.
  final String value;

  @override
  bool operator ==(Object other) =>
      other is Attribute && other.name == name && other.value == value;

  @override
  int get hashCode => Object.hash(name, value);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Attribute { name: ${_q(name)}, value: ${_q(value)} }';
}

/// A text node.
final class Text {
  const Text({required this.data});

  /// The text data.
  final String data;

  @override
  bool operator ==(Object other) => other is Text && other.data == data;

  @override
  int get hashCode => data.hashCode;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Text { data: ${_q(data)} }';
}

/// A comment node.
final class Comment {
  const Comment({required this.data});

  /// The comment data.
  final String data;

  @override
  bool operator ==(Object other) => other is Comment && other.data == data;

  @override
  int get hashCode => data.hashCode;

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() => 'Comment { data: ${_q(data)} }';
}

/// A processing instruction node.
final class ProcessingInstruction {
  const ProcessingInstruction({required this.target, required this.data});

  /// The target.
  final String target;

  /// The data.
  final String data;

  @override
  bool operator ==(Object other) =>
      other is ProcessingInstruction &&
      other.target == target &&
      other.data == data;

  @override
  int get hashCode => Object.hash(target, data);

  /// Byte-exact with the reference's derived `Debug` (probed).
  @override
  String toString() =>
      'ProcessingInstruction { target: ${_q(target)}, data: ${_q(data)} }';
}

/// Render [s] as `Some("...")` or `None`, like `Option<String>`'s `Debug`.
String _o(String? s) => s == null ? 'None' : 'Some(${_q(s)})';

/// Quote [s] like Rust's `{:?}` Debug format for strings.
String _q(String s) => '"${_debugEscape(s)}"';

/// Escape [s] like Rust's `{:?}` Debug format for strings.
///
/// Short forms (`\"`, `\\`, `\n`, `\r`, `\t`, `\0`), then
/// `\u{hex}` for every other non-printable scalar: C0, DEL, C1,
/// spaces other than U+0020, line/paragraph separators, format
/// controls, private use, and noncharacters. Adapted from the
/// probe-verified lane-46 table.
///
/// Known boundary (shared with lane 46): unassigned (Cn)
/// scalars print raw here while Rust escapes them — matching
/// that needs Rust's exact Unicode tables. Differentials keep
/// display strings away from Cn scalars.
String _debugEscape(String s) {
  final out = StringBuffer();
  for (final rune in s.runes) {
    if (rune == 0x22) {
      out.write('\\"');
    } else if (rune == 0x5C) {
      out.write('\\\\');
    } else if (rune == 0x0A) {
      out.write('\\n');
    } else if (rune == 0x0D) {
      out.write('\\r');
    } else if (rune == 0x09) {
      out.write('\\t');
    } else if (rune == 0x00) {
      out.write('\\0');
    } else if (rune < 0x20 ||
        (rune >= 0x7F && rune <= 0x9F) ||
        _isUnprintable(rune)) {
      out.write('\\u{${rune.toRadixString(16)}}');
    } else {
      out.writeCharCode(rune);
    }
  }
  return out.toString();
}

/// Non-printable scalars above U+009F, as inclusive ranges: Zs
/// sans space, Zl, Zp, Cf, Co, and FDD0–FDEF (noncharacters
/// U+nFFFE/F are handled by the trailing rule).
bool _isUnprintable(int r) {
  const ranges = [
    (0xA0, 0xA0),
    (0x1680, 0x1680),
    (0x2000, 0x200A),
    (0x2028, 0x2029),
    (0x202F, 0x202F),
    (0x205F, 0x205F),
    (0x3000, 0x3000),
    (0xAD, 0xAD),
    (0x600, 0x605),
    (0x61C, 0x61C),
    (0x6DD, 0x6DD),
    (0x70F, 0x70F),
    (0x890, 0x891),
    (0x8E2, 0x8E2),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x13430, 0x13438),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
    (0xE0100, 0xE01EF),
    (0xE000, 0xF8FF),
    (0xF0000, 0xFFFFD),
    (0x100000, 0x10FFFD),
    (0xFDD0, 0xFDEF),
  ];
  for (final range in ranges) {
    if (r >= range.$1 && r <= range.$2) {
      return true;
    }
  }
  return (r & 0xFFFF) >= 0xFFFE;
}
