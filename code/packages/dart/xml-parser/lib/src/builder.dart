/// The AST builder: turn a raw [ASTNode] tree into an [XmlDocument].
///
/// Public-in-src but NOT re-exported from the barrel: the reference
/// keeps this module private, and so does this lane's public surface.
/// Tests import this file directly for the white-box unit tests of
/// [stripQuotes], [parseXmlDeclaration], and [pseudoAttr].
library;

import 'package:coding_adventures_lexer/lexer.dart';
import 'package:coding_adventures_parser/parser.dart';

import 'ast.dart';
import 'namespace.dart';

/// Return the raw source text of a leaf token child, or `null` if
/// this child is a sub-node rather than a token.
String? _tokenValue(Object child) => child is Token ? child.value : null;

/// Return the grammar token-type name of a leaf token child (e.g.
/// "TAG_NAME"), or `null` if this child is a sub-node.
String? _tokenType(Object child) => child is Token ? child.type : null;

/// Position (line, column) of a node, for error reporting.
(int?, int?) _nodePosition(ASTNode node) => (node.startLine, node.startColumn);

/// Return the first child that is a sub-node (skipping leaf tokens).
ASTNode? _firstChildNode(ASTNode node) {
  for (final child in node.children) {
    if (child is ASTNode) return child;
  }
  return null;
}

/// Build an [XmlDocument] from the root `document` grammar node.
XmlDocument buildDocument(ASTNode root) {
  // The `document` rule is: { misc } element { misc }. Its children
  // are a flat list of `Node(misc)` and one `Node(element)`. We scan
  // for the XML declaration among the leading misc items and for the
  // single element.
  String? version;
  String? encoding;
  XmlElement? rootElement;

  for (final child in root.children) {
    if (child is! ASTNode) continue;
    switch (child.ruleName) {
      case 'misc':
        // misc wraps a single pi or comment. Only a `<?xml ...?>` PI
        // carries the version/encoding we care about at this level.
        final inner = _firstChildNode(child);
        if (inner != null && inner.ruleName == 'pi') {
          final decl = readPi(inner);
          if (decl != null && decl.$1 == 'xml') {
            final parsed = parseXmlDeclaration(decl.$2);
            version = parsed.$1;
            encoding = parsed.$2;
          }
        }
      case 'element':
        final ns = NamespaceStack();
        rootElement = buildElement(child, ns);
      default:
        break;
    }
  }

  final resolved = rootElement;
  if (resolved == null) {
    throw const XmlParseError(message: 'document has no root element');
  }
  return XmlDocument(root: resolved, version: version, encoding: encoding);
}

/// Build an [XmlElement] from an `element` node (which wraps either
/// an `empty_element` or a `container_element`).
XmlElement buildElement(ASTNode elementNode, NamespaceStack ns) {
  final inner = _firstChildNode(elementNode);
  if (inner == null) {
    final (l, c) = _nodePosition(elementNode);
    throw XmlParseError(message: 'malformed element node', line: l, column: c);
  }
  switch (inner.ruleName) {
    case 'empty_element':
      return buildStartTag(inner, const [], ns);
    case 'container_element':
      return buildContainer(inner, ns);
    default:
      throw XmlParseError(
          message: "unexpected element kind '${inner.ruleName}'",
          line: inner.startLine,
          column: inner.startColumn);
  }
}

/// Build a container element: start tag, content children, and the
/// matching end tag (whose name we verify against the start tag).
XmlElement buildContainer(ASTNode node, NamespaceStack ns) {
  // Split the children at TAG_CLOSE: everything before is the start
  // tag (name + attributes); everything after, up to CLOSE_TAG_START,
  // is content; then CLOSE_TAG_START TAG_NAME TAG_CLOSE.
  final children = node.children;

  // Find the index of the first TAG_CLOSE (end of the start tag).
  var startTagClose = -1;
  for (var i = 0; i < children.length; i++) {
    if (_tokenType(children[i]) == 'TAG_CLOSE') {
      startTagClose = i;
      break;
    }
  }
  if (startTagClose < 0) {
    final (l, c) = _nodePosition(node);
    throw XmlParseError(message: "start tag missing '>'", line: l, column: c);
  }

  // Find CLOSE_TAG_START (start of the end tag).
  var closeStart = -1;
  for (var i = 0; i < children.length; i++) {
    if (_tokenType(children[i]) == 'CLOSE_TAG_START') {
      closeStart = i;
      break;
    }
  }
  if (closeStart < 0) {
    final (l, c) = _nodePosition(node);
    throw XmlParseError(
        message: 'element missing closing tag', line: l, column: c);
  }

  final startSlice = children.sublist(0, startTagClose);
  final contentSlice = children.sublist(startTagClose + 1, closeStart);

  // The end tag name is the TAG_NAME between CLOSE_TAG_START and its
  // TAG_CLOSE.
  String? endName;
  for (var i = closeStart + 1; i < children.length; i++) {
    if (_tokenType(children[i]) == 'TAG_NAME') {
      endName = _tokenValue(children[i]);
      break;
    }
  }
  if (endName == null) {
    final (l, c) = _nodePosition(node);
    throw XmlParseError(
        message: 'closing tag missing name', line: l, column: c);
  }

  // Build the element from its start tag (this pushes a namespace
  // scope).
  String? startName;
  for (final child in startSlice) {
    if (_tokenType(child) == 'TAG_NAME') {
      startName = _tokenValue(child);
      break;
    }
  }
  if (startName == null) {
    final (l, c) = _nodePosition(node);
    throw XmlParseError(message: 'start tag missing name', line: l, column: c);
  }

  // Well-formedness: start and end names must be the *raw* qualified
  // names matched literally (XML matches on the qname text, prefix
  // included).
  if (startName != endName) {
    final (l, c) = _nodePosition(node);
    throw XmlParseError(
        message: 'mismatched tags: <$startName> closed by </$endName>',
        line: l,
        column: c);
  }

  return buildStartTag(node, contentSlice, ns);
}

/// Build an element from a node whose children begin with the start
/// tag (`OPEN_TAG_START TAG_NAME attribute*`), with
/// [contentChildren] supplying the already-sliced content nodes
/// (empty for a self-closing element).
///
/// This function owns the namespace scope lifecycle: it collects this
/// tag's `xmlns` declarations, pushes a scope, resolves names and
/// builds children, then pops.
XmlElement buildStartTag(
    ASTNode node, List<Object> contentChildren, NamespaceStack ns) {
  // Collect the raw (qname, raw_value) attribute pairs and the
  // element's own qualified name.
  final rawAttributes = <(String, String)>[];
  String? elementQname;
  var seenTagName = false;

  for (final child in node.children) {
    // Stop scanning the start tag once we reach its closing token:
    // for a container the first TAG_CLOSE ends the start tag; for an
    // empty element SELF_CLOSE ends it.
    final type = _tokenType(child);
    if (type == 'TAG_CLOSE' || type == 'SELF_CLOSE') break;
    if (type == 'TAG_NAME' && !seenTagName) {
      elementQname = _tokenValue(child);
      seenTagName = true;
      continue;
    }
    if (child is ASTNode && child.ruleName == 'attribute') {
      rawAttributes.add(readAttribute(child));
    }
  }

  final qname = elementQname;
  if (qname == null) {
    final (l, c) = _nodePosition(node);
    throw XmlParseError(message: 'element has no name', line: l, column: c);
  }

  // --- Namespace declarations from this tag's attributes ---
  final declarations = <String, String>{};
  final normalAttrs = <(String, String)>[];
  for (final (attrQname, rawValue) in rawAttributes) {
    final decoded = decodeEntities(stripQuotes(rawValue));
    if (attrQname == 'xmlns') {
      // Default-namespace declaration; key "" in the scope map.
      declarations[''] = decoded;
    } else if (attrQname.startsWith('xmlns:')) {
      final prefix = attrQname.substring('xmlns:'.length);
      if (prefix.isEmpty) {
        final (l, c) = _nodePosition(node);
        throw XmlParseError(
            message: "malformed namespace declaration 'xmlns:'",
            line: l,
            column: c);
      }
      declarations[prefix] = decoded;
    } else {
      normalAttrs.add((attrQname, decoded));
    }
  }

  ns.push(declarations);

  try {
    // --- Resolve the element name ---
    final (prefix, local) = splitQname(qname);
    final namespaceUri = ns.resolvePrefix(prefix);

    // --- Resolve attribute names ---
    // Per the XML Namespaces spec, an *unprefixed* attribute is in no
    // namespace even when a default namespace is in scope. Only
    // prefixed attributes get a namespace URI.
    final attributes = <XmlAttribute>[];
    for (final (attrQname, value) in normalAttrs) {
      final (aprefix, alocal) = splitQname(attrQname);
      final auri = aprefix.isEmpty ? null : ns.resolvePrefix(aprefix);
      attributes.add(
          XmlAttribute(namespaceUri: auri, localName: alocal, value: value));
    }

    // --- Build children ---
    final children = buildChildren(contentChildren, ns);

    return XmlElement(
        namespaceUri: namespaceUri,
        localName: local,
        attributes: attributes,
        children: children);
  } finally {
    // Pop the scope *whether or not* child building failed, keeping
    // the scope stack balanced even on the error path (the reference
    // pops before propagating for the same reason).
    ns.pop();
  }
}

/// Build the list of child nodes for an element from its `content`
/// slice.
List<XmlNode> buildChildren(List<Object> contentChildren, NamespaceStack ns) {
  final out = <XmlNode>[];
  // Pending text accumulator: adjacent TEXT / ENTITY_REF / CHAR_REF
  // fragments merge into ONE TextNode. A StringBuffer (not immutable
  // `+` per fragment) keeps this linear — per-fragment string
  // concatenation would be O(k²) in attacker-controlled fragment
  // count (the reference gets this free via Rust's amortized
  // String::push_str; Dart strings are immutable, so the buffer is
  // spelled out).
  final pendingText = StringBuffer();
  var hasPendingText = false;
  void flushText() {
    if (hasPendingText) {
      out.add(TextNode(pendingText.toString()));
      pendingText.clear();
      hasPendingText = false;
    }
  }

  for (final child in contentChildren) {
    // Each content item is a `Node(content)` wrapping one thing.
    if (child is! ASTNode || child.ruleName != 'content') continue;
    // The content node has exactly one child: a sub-node (element,
    // comment, cdata, pi) or a leaf token (TEXT, CHAR_REF,
    // ENTITY_REF).
    if (child.children.isEmpty) continue;
    final inner = child.children.first;
    if (inner is ASTNode) {
      // Pending text precedes this child in document order — flush
      // first so node order is preserved.
      flushText();
      switch (inner.ruleName) {
        case 'element':
          out.add(ElementNode(buildElement(inner, ns)));
        case 'comment':
          out.add(CommentNode(readComment(inner)));
        case 'cdata':
          out.add(CDataNode(readCdata(inner)));
        case 'pi':
          final pi = readPi(inner);
          if (pi != null) {
            out.add(ProcessingInstructionNode(pi.$1, pi.$2));
          }
        default:
          break;
      }
    } else if (inner is Token) {
      switch (inner.type) {
        case 'TEXT':
        case 'ENTITY_REF':
        case 'CHAR_REF':
          pendingText.write(decodeEntities(inner.value));
          hasPendingText = true;
        default:
          break;
      }
    }
  }
  flushText();
  return out;
}

/// Read an `attribute` node into a `(qname, raw_value_with_quotes)`
/// record.
(String, String) readAttribute(ASTNode node) {
  String? name;
  String? value;
  for (final child in node.children) {
    switch (_tokenType(child)) {
      case 'TAG_NAME':
        name = _tokenValue(child);
      case 'ATTR_VALUE':
        value = _tokenValue(child);
      default:
        break;
    }
  }
  final n = name;
  final v = value;
  if (n == null || v == null) {
    final (l, c) = _nodePosition(node);
    throw XmlParseError(message: 'malformed attribute', line: l, column: c);
  }
  return (n, v);
}

/// Read a `comment` node's text (empty for `<!---->`).
///
/// The grammar allows `{ COMMENT_TEXT }` (zero or more): concatenating
/// every COMMENT_TEXT child in order reassembles the original text.
String readComment(ASTNode node) {
  final out = StringBuffer();
  for (final child in node.children) {
    if (_tokenType(child) == 'COMMENT_TEXT') {
      out.write(_tokenValue(child) ?? '');
    }
  }
  return out.toString();
}

/// Read a `cdata` node's verbatim text (empty for `<![CDATA[]]>`).
String readCdata(ASTNode node) {
  final out = StringBuffer();
  for (final child in node.children) {
    if (_tokenType(child) == 'CDATA_TEXT') {
      out.write(_tokenValue(child) ?? '');
    }
  }
  return out.toString();
}

/// Read a `pi` node into a `(target, text)` record. The text is
/// verbatim, with leading whitespace trimmed for convenience.
(String, String)? readPi(ASTNode node) {
  String? target;
  final text = StringBuffer();
  for (final child in node.children) {
    switch (_tokenType(child)) {
      case 'PI_TARGET':
        target = _tokenValue(child);
      case 'PI_TEXT':
        text.write(_tokenValue(child) ?? '');
      default:
        break;
    }
  }
  final t = target;
  if (t == null) return null;
  return (t, text.toString().trimLeft());
}

/// Strip one matching pair of surrounding quotes from a raw
/// ATTR_VALUE. The lexer guarantees the value starts and ends with
/// the same quote char, but we defensively handle the degenerate
/// case.
String stripQuotes(String raw) {
  if (raw.length >= 2) {
    final first = raw[0];
    final last = raw[raw.length - 1];
    if ((first == '"' || first == "'") && first == last) {
      return raw.substring(1, raw.length - 1);
    }
  }
  return raw;
}

/// Parse the pseudo-attributes of an XML declaration's text
/// (`version="1.0" encoding="UTF-8"`) into a `(version, encoding)`
/// record.
(String?, String?) parseXmlDeclaration(String text) =>
    (pseudoAttr(text, 'version'), pseudoAttr(text, 'encoding'));

/// Extract `name="value"` (or single-quoted) from a declaration
/// fragment.
String? pseudoAttr(String text, String name) {
  final idx = text.indexOf(name);
  if (idx < 0) return null;
  var after = text.substring(idx + name.length).trimLeft();
  if (!after.startsWith('=')) return null;
  after = after.substring(1).trimLeft();
  if (after.isEmpty) return null;
  final quote = after[0];
  if (quote != '"' && quote != "'") return null;
  final rest = after.substring(1);
  final end = rest.indexOf(quote);
  if (end < 0) return null;
  return rest.substring(0, end);
}
