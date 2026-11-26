/// The XML Abstract Syntax Tree (AST): the shape of a parsed
/// document — the data structures the builder builds and downstream
/// consumers (an OPC package reader, in the OOXML effort) walk.
///
/// A resolved name is the pair `(namespaceUri, localName)`: prefixes
/// are local shorthands, thrown away once resolved, and code compares
/// against the stable URI. URIs are **case-sensitive**.
library;

/// A whole parsed XML document.
///
/// The XML declaration `<?xml version="1.0" encoding="UTF-8"?>` is
/// not stored as a node in the tree — instead its `version` and
/// `encoding` pseudo-attributes are lifted onto this object.
/// Everything else in a well-formed document hangs off the single
/// [root] element.
final class XmlDocument {
  const XmlDocument({required this.root, this.version, this.encoding});

  /// The single root element (XML documents have exactly one).
  final XmlElement root;

  /// The `version` from the XML declaration, if one was present.
  final String? version;

  /// The `encoding` from the XML declaration, if one was present.
  final String? encoding;

  @override
  bool operator ==(Object other) =>
      other is XmlDocument &&
      other.root == root &&
      other.version == version &&
      other.encoding == encoding;

  @override
  int get hashCode => Object.hash(root, version, encoding);

  @override
  String toString() =>
      'XmlDocument(root: $root, version: $version, encoding: $encoding)';
}

/// A single XML element: a resolved name, its attributes, and its
/// children.
final class XmlElement {
  const XmlElement({
    this.namespaceUri,
    required this.localName,
    this.attributes = const [],
    this.children = const [],
  });

  /// The resolved namespace URI, or `null` if the element is in no
  /// namespace.
  final String? namespaceUri;

  /// The local part of the element's name (the part after the
  /// `prefix:`). For `<w:p>` this is `"p"`; for `<note>` it is
  /// `"note"`.
  final String localName;

  /// The element's attributes, in document order.
  final List<XmlAttribute> attributes;

  /// The element's children, in document order.
  final List<XmlNode> children;

  Iterable<XmlElement> _childElements() sync* {
    for (final child in children) {
      if (child is ElementNode) yield child.element;
    }
  }

  /// Find the first *direct child element* matching a resolved name.
  ///
  /// [uri] is the namespace to match: pass a URI to require a
  /// specific namespace, or `null` to require that the child is in
  /// *no* namespace. [local] is the local name. Only direct children
  /// are searched (not grandchildren).
  XmlElement? getChild(String? uri, String local) {
    for (final e in _childElements()) {
      if (e.namespaceUri == uri && e.localName == local) return e;
    }
    return null;
  }

  /// Like [getChild] but returns *every* matching direct child
  /// element, in document order. Handy for repeated elements such as
  /// `<Default>` / `<Override>` entries in `[Content_Types].xml`.
  List<XmlElement> getChildren(String? uri, String local) => [
        for (final e in _childElements())
          if (e.namespaceUri == uri && e.localName == local) e,
      ];

  /// Look up an attribute value by resolved name, returning the
  /// (already entity-decoded) value if present.
  ///
  /// Remember the asymmetry: an unprefixed attribute is in *no*
  /// namespace even when the element sits inside a default namespace,
  /// so most OPC attributes are looked up with `uri == null`.
  String? getAttr(String? uri, String local) {
    for (final a in attributes) {
      if (a.namespaceUri == uri && a.localName == local) return a.value;
    }
    return null;
  }

  /// Concatenate all descendant text — the element's text nodes and
  /// CDATA sections, plus those of every nested element, in document
  /// order. Comments and processing instructions contribute nothing.
  String textContent() {
    final out = StringBuffer();
    _collectText(out);
    return out.toString();
  }

  void _collectText(StringBuffer out) {
    for (final child in children) {
      final c = child;
      if (c is TextNode) {
        out.write(c.text);
      } else if (c is CDataNode) {
        out.write(c.text);
      } else if (c is ElementNode) {
        c.element._collectText(out);
      }
    }
  }

  @override
  bool operator ==(Object other) =>
      other is XmlElement &&
      other.namespaceUri == namespaceUri &&
      other.localName == localName &&
      _attrsEqual(other.attributes, attributes) &&
      _nodesEqual(other.children, children);

  @override
  int get hashCode => Object.hash(namespaceUri, localName,
      Object.hashAll(attributes), Object.hashAll(children));

  @override
  String toString() =>
      'XmlElement($namespaceUri, $localName, $attributes, $children)';
}

/// A resolved attribute: name pair plus its decoded value.
final class XmlAttribute {
  const XmlAttribute({
    this.namespaceUri,
    required this.localName,
    required this.value,
  });

  /// The resolved namespace URI, or `null`. Note that `xmlns` and
  /// `xmlns:prefix` declarations are *consumed* during parsing and
  /// never appear here as attributes.
  final String? namespaceUri;

  /// The local part of the attribute name.
  final String localName;

  /// The attribute value, with surrounding quotes stripped and entity
  /// / character references decoded.
  final String value;

  @override
  bool operator ==(Object other) =>
      other is XmlAttribute &&
      other.namespaceUri == namespaceUri &&
      other.localName == localName &&
      other.value == value;

  @override
  int get hashCode => Object.hash(namespaceUri, localName, value);

  @override
  String toString() => 'XmlAttribute($namespaceUri, $localName, "$value")';
}

/// One child in an element's content list: a nested element, text,
/// CDATA, a comment, or a processing instruction.
sealed class XmlNode {
  const XmlNode();
}

/// A nested element child.
final class ElementNode extends XmlNode {
  const ElementNode(this.element);

  final XmlElement element;

  @override
  bool operator ==(Object other) =>
      other is ElementNode && other.element == element;

  @override
  int get hashCode => element.hashCode;

  @override
  String toString() => 'ElementNode($element)';
}

/// A run of character data, with entity / character references
/// already decoded.
final class TextNode extends XmlNode {
  const TextNode(this.text);

  final String text;

  @override
  bool operator ==(Object other) => other is TextNode && other.text == text;

  @override
  int get hashCode => text.hashCode;

  @override
  String toString() => 'TextNode("$text")';
}

/// The verbatim contents of a `<![CDATA[ ... ]]>` section. CDATA is
/// *not* entity-decoded.
final class CDataNode extends XmlNode {
  const CDataNode(this.text);

  final String text;

  @override
  bool operator ==(Object other) => other is CDataNode && other.text == text;

  @override
  int get hashCode => text.hashCode;

  @override
  String toString() => 'CDataNode("$text")';
}

/// A `<!-- ... -->` comment's text (without the delimiters).
final class CommentNode extends XmlNode {
  const CommentNode(this.text);

  final String text;

  @override
  bool operator ==(Object other) => other is CommentNode && other.text == text;

  @override
  int get hashCode => text.hashCode;

  @override
  String toString() => 'CommentNode("$text")';
}

/// A processing instruction `<?target text?>` (other than the XML
/// declaration, which is lifted onto [XmlDocument]).
final class ProcessingInstructionNode extends XmlNode {
  const ProcessingInstructionNode(this.target, this.text);

  /// The PI target (the name right after `<?`).
  final String target;

  /// The rest of the PI, verbatim (may be empty).
  final String text;

  @override
  bool operator ==(Object other) =>
      other is ProcessingInstructionNode &&
      other.target == target &&
      other.text == text;

  @override
  int get hashCode => Object.hash(target, text);

  @override
  String toString() => 'ProcessingInstructionNode($target, "$text")';
}

/// A failure to parse XML source into an [XmlDocument].
///
/// Carries an optional 1-based line / column so callers can point at
/// the offending spot.
final class XmlParseError implements Exception {
  const XmlParseError({required this.message, this.line, this.column});

  /// A human-readable description of what went wrong.
  final String message;

  /// The 1-based line where the problem was detected, if known.
  final int? line;

  /// The 1-based column where the problem was detected, if known.
  final int? column;

  @override
  bool operator ==(Object other) =>
      other is XmlParseError &&
      other.message == message &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(message, line, column);

  @override
  String toString() {
    final l = line;
    final c = column;
    if (l != null && c != null) return '$message (line $l, column $c)';
    if (l != null) return '$message (line $l)';
    return message;
  }
}

bool _attrsEqual(List<XmlAttribute> a, List<XmlAttribute> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}

bool _nodesEqual(List<XmlNode> a, List<XmlNode> b) {
  if (a.length != b.length) return false;
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) return false;
  }
  return true;
}
