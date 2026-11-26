/// Namespace resolution and entity decoding — the two
/// context-sensitive jobs the grammar can't do.
library;

import 'ast.dart';

/// The reserved URI bound to the `xml` prefix.
const String xmlNamespace = 'http://www.w3.org/XML/1998/namespace';

/// The reserved URI bound to the `xmlns` prefix.
const String xmlnsNamespace = 'http://www.w3.org/2000/xmlns/';

/// A stack of namespace bindings, one frame per open element.
///
/// Namespace declarations are *scoped* to the element they appear on
/// and to that element's descendants. Resolution walks the stack from
/// the top (innermost) down, so an inner declaration shadows an outer
/// one with the same prefix.
final class NamespaceStack {
  /// One map per scope. `frames[0]` is the outermost element's
  /// declarations. A key of `""` is the *default* namespace.
  final List<Map<String, String>> _frames = [];

  /// Push a new scope. Call this on entering a start tag, *before*
  /// recording that tag's `xmlns` declarations, so those declarations
  /// land in the new frame and are popped when the element closes.
  void push(Map<String, String> declarations) {
    _frames.add(declarations);
  }

  /// Pop the innermost scope. Call this when an element closes.
  void pop() {
    _frames.removeLast();
  }

  /// Resolve a *prefix* to a namespace URI.
  ///
  /// - An empty prefix (`""`) asks for the default namespace; if none
  ///   is in scope the result is `null` (the "no namespace" case).
  /// - The reserved `xml` / `xmlns` prefixes always resolve.
  /// - Any other unbound prefix throws [XmlParseError].
  String? resolvePrefix(String prefix) {
    if (prefix == 'xml') return xmlNamespace;
    if (prefix == 'xmlns') return xmlnsNamespace;
    // Walk from innermost frame outward.
    for (var i = _frames.length - 1; i >= 0; i--) {
      final uri = _frames[i][prefix];
      if (uri != null) {
        // A binding to the empty string "undeclares" the default
        // namespace (`xmlns=""`), which means "no namespace".
        if (uri.isEmpty) return null;
        return uri;
      }
    }
    if (prefix.isEmpty) {
      // No default namespace in scope → element is in no namespace.
      return null;
    }
    throw XmlParseError(message: "unbound namespace prefix '$prefix'");
  }
}

/// Split a raw name like `w:p` into a `(prefix, local)` record.
///
/// A name with no colon has an empty prefix. A name is malformed if
/// it has more than one colon, an empty prefix before a colon
/// (`:p`), or an empty local part (`w:`).
(String, String) splitQname(String qname) {
  final idx = qname.indexOf(':');
  if (idx < 0) return ('', qname);
  final prefix = qname.substring(0, idx);
  final local = qname.substring(idx + 1);
  if (prefix.isEmpty || local.isEmpty || local.contains(':')) {
    throw XmlParseError(message: "malformed qualified name '$qname'");
  }
  return (prefix, local);
}

/// Decode XML entity and character references inside a run of text.
///
/// Handles the five predefined entities and both flavours of numeric
/// character reference (`&#N;` decimal, `&#xH;`/`&#XH;` hex).
/// CDATA content must **not** be passed through this function — it is
/// verbatim. An `&` that does not begin a well-formed reference
/// throws, which is what a strict XML parser should do.
String decodeEntities(String input) {
  final out = StringBuffer();
  var i = 0;
  while (i < input.length) {
    final ch = input[i];
    if (ch != '&') {
      out.write(ch);
      i++;
      continue;
    }
    // Gather everything up to the terminating ';'.
    final end = input.indexOf(';', i + 1);
    if (end < 0) {
      throw const XmlParseError(
          message: "unterminated entity reference (missing ';')");
    }
    final name = input.substring(i + 1, end);
    out.write(_decodeOneReference(name));
    i = end + 1;
  }
  return out.toString();
}

/// Decode the body of a single reference — the text between `&` and `;`.
String _decodeOneReference(String name) {
  // Numeric character references start with '#'.
  if (name.startsWith('#')) {
    final rest = name.substring(1);
    final int code;
    if (rest.startsWith('x') || rest.startsWith('X')) {
      code = int.tryParse(rest.substring(1), radix: 16) ?? -1;
      if (code < 0) throw _badRef(name);
    } else {
      code = int.tryParse(rest) ?? -1;
      if (code < 0) throw _badRef(name);
    }
    // Mirror u32 + char::from_u32 exactly: out-of-u32-range is
    // malformed; surrogates and beyond-plane-max are invalid scalar
    // values. (Dart's int.parse accepts a leading '+' like Rust's
    // from_str_radix/parse::<u32>, and rejects '-' via the < 0 arm
    // exactly where u32 would Err.)
    if (code > 0xffffffff) throw _badRef(name);
    if (code > 0x10ffff || (code >= 0xd800 && code <= 0xdfff)) {
      throw XmlParseError(
          message: "character reference '&#$name;' is not a valid code point");
    }
    return String.fromCharCode(code);
  }

  // Named entity references — only the five predefined ones are
  // supported (this parser has no DTD, so no custom entities exist).
  switch (name) {
    case 'amp':
      return '&';
    case 'lt':
      return '<';
    case 'gt':
      return '>';
    case 'apos':
      return "'";
    case 'quot':
      return '"';
    default:
      throw XmlParseError(message: "unknown entity reference '&$name;'");
  }
}

XmlParseError _badRef(String name) =>
    XmlParseError(message: "malformed character reference '&$name;'");
