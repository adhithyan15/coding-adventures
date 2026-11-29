import 'dart:typed_data';

/// The failure class for malformed data in a historical Web profile.
enum HistoricalWebErrorKind {
  invalidAddress,
  invalidRequest,
  invalidResponse,
  invalidUnicode,
}

/// A typed profile error. [offset] is a zero-based octet or UTF-16 index.
final class HistoricalWebException implements Exception {
  const HistoricalWebException(this.kind, this.offset, this.message);

  final HistoricalWebErrorKind kind;
  final int? offset;
  final String message;

  @override
  String toString() => 'HistoricalWebException($kind, $offset): $message';
}

/// One immutable node in an [HtmlDocument]'s flat arena.
final class HtmlNode {
  const HtmlNode({
    required this.kind,
    required this.parentIndex,
    required this.firstChildIndex,
    required this.nextSiblingIndex,
    required this.tag,
    required this.text,
    required this.firstAttributeIndex,
    required this.attributeCount,
  });

  final String kind;
  final int parentIndex;
  final int firstChildIndex;
  final int nextSiblingIndex;
  final String? tag;
  final String? text;
  final int firstAttributeIndex;
  final int attributeCount;
}

/// One immutable recognized HTML attribute; null is distinct from `""`.
final class HtmlAttribute {
  const HtmlAttribute({required this.name, required this.value});

  final String name;
  final String? value;
}

/// An immutable flat arena of HTML nodes and recognized attributes.
final class HtmlDocument {
  HtmlDocument._(this.nodes, this.attributes, this.rootCount, this.firstRoot);

  final List<HtmlNode> nodes;
  final List<HtmlAttribute> attributes;
  final int rootCount;
  final int firstRoot;

  int get nodeCount => nodes.length;
  int get attributeCount => attributes.length;

  HtmlNode? nodeAt(int index) =>
      index >= 0 && index < nodes.length ? nodes[index] : null;

  HtmlAttribute? attributeAt(int index) =>
      index >= 0 && index < attributes.length ? attributes[index] : null;
}

/// Encodes a nonempty printable-ASCII address as `GET SP address CRLF`.
Uint8List encodeHttp09Request(Uint8List address) {
  final input = Uint8List.fromList(address);
  if (input.isEmpty) {
    _fail(
      HistoricalWebErrorKind.invalidAddress,
      null,
      'HTTP/0.9 address must not be empty',
    );
  }
  for (var i = 0; i < input.length; i++) {
    if (input[i] < 0x21 || input[i] > 0x7e) {
      _fail(
        HistoricalWebErrorKind.invalidAddress,
        i,
        'HTTP/0.9 address must contain printable ASCII bytes',
      );
    }
  }
  final result = Uint8List(input.length + 6);
  result.setRange(0, 4, const [0x47, 0x45, 0x54, 0x20]);
  result.setRange(4, 4 + input.length, input);
  result[result.length - 2] = 13;
  result[result.length - 1] = 10;
  return result;
}

/// Parses exactly one `GET SP address` line terminated by LF or CRLF.
Uint8List parseHttp09Request(Uint8List wire) {
  final input = Uint8List.fromList(wire);
  const prefix = [0x47, 0x45, 0x54, 0x20];
  for (var i = 0; i < input.length && i < prefix.length; i++) {
    if (input[i] != prefix[i]) {
      _fail(
        HistoricalWebErrorKind.invalidRequest,
        i,
        'Malformed HTTP/0.9 request',
      );
    }
  }
  if (input.length < prefix.length) {
    _fail(
      HistoricalWebErrorKind.invalidRequest,
      input.length,
      'Malformed HTTP/0.9 request',
    );
  }
  if (input.isEmpty || input.last != 10) {
    _fail(
      HistoricalWebErrorKind.invalidRequest,
      input.length,
      'Malformed HTTP/0.9 request',
    );
  }
  final ending = input.length >= 2 && input[input.length - 2] == 13 ? 2 : 1;
  final addressLength = input.length - 4 - ending;
  if (addressLength <= 0) {
    _fail(
      HistoricalWebErrorKind.invalidRequest,
      4,
      'HTTP/0.9 address must not be empty',
    );
  }
  for (var i = 4; i < 4 + addressLength; i++) {
    if (input[i] < 0x21 || input[i] > 0x7e) {
      _fail(
        HistoricalWebErrorKind.invalidRequest,
        i,
        'HTTP/0.9 address must contain printable ASCII bytes',
      );
    }
  }
  return Uint8List.fromList(input.sublist(4, 4 + addressLength));
}

/// Accepts an ASCII response byte stream and preserves all accepted octets.
String decodeHttp09Response(Uint8List body) {
  final input = Uint8List.fromList(body);
  for (var i = 0; i < input.length; i++) {
    if (input[i] > 0x7f) {
      _fail(
        HistoricalWebErrorKind.invalidResponse,
        i,
        'HTTP/0.9 response must contain ASCII bytes',
      );
    }
  }
  return String.fromCharCodes(input);
}

/// Parses HTML Tags 1992 after rejecting isolated UTF-16 surrogates.
HtmlDocument parseHtmlTags1992(String source) {
  final invalid = _invalidScalarOffset(source);
  if (invalid != null) {
    _fail(
      HistoricalWebErrorKind.invalidUnicode,
      invalid,
      'HTML input is not valid Unicode scalar text',
    );
  }
  return _HtmlParser(source.replaceAll('\r\n', '\n')).parse();
}

/// Returns the first isolated UTF-16 surrogate code unit, if any.
int? _invalidScalarOffset(String source) {
  var i = 0;
  while (i < source.length) {
    final unit = source.codeUnitAt(i);
    if (unit >= 0xd800 && unit <= 0xdbff) {
      if (i + 1 < source.length) {
        final next = source.codeUnitAt(i + 1);
        if (next >= 0xdc00 && next <= 0xdfff) {
          i += 2;
          continue;
        }
      }
      return i;
    }
    if (unit >= 0xdc00 && unit <= 0xdfff) return i;
    i++;
  }
  return null;
}

Never _fail(HistoricalWebErrorKind kind, int? offset, String message) =>
    throw HistoricalWebException(kind, offset, message);

const _containers = <String>{
  'title',
  'address',
  'a',
  'h1',
  'h2',
  'h3',
  'h4',
  'h5',
  'h6',
  'ul',
  'menu',
  'dir',
  'li',
  'dl',
  'dt',
  'dd',
  'xmp',
  'listing',
};
const _empty = <String>{'p', 'isindex'};
const _known = <String>{..._containers, ..._empty, 'plaintext'};
const _lists = <String>{'ul', 'menu', 'dir'};
const _terms = <String>{'dt', 'dd'};
const _headings = <String>{'h1', 'h2', 'h3', 'h4', 'h5', 'h6'};
const _space = <int>{0x20, 0x09, 0x0a, 0x0d, 0x0c};

final class _NodeBuilder {
  _NodeBuilder({
    required this.kind,
    required this.parentIndex,
    required this.tag,
    required this.text,
    required this.firstAttributeIndex,
    required this.attributeCount,
  });

  final String kind;
  final int parentIndex;
  final String? tag;
  final String? text;
  final int firstAttributeIndex;
  final int attributeCount;
  int firstChildIndex = -1;
  int nextSiblingIndex = -1;

  HtmlNode freeze() => HtmlNode(
        kind: kind,
        parentIndex: parentIndex,
        firstChildIndex: firstChildIndex,
        nextSiblingIndex: nextSiblingIndex,
        tag: tag,
        text: text,
        firstAttributeIndex: firstAttributeIndex,
        attributeCount: attributeCount,
      );
}

final class _Frame {
  const _Frame(this.tag, this.nodeIndex);
  final String tag;
  final int nodeIndex;
}

final class _Tag {
  const _Tag(this.closing, this.name, this.rawAttributes, this.consumed);
  final bool closing;
  final String name;
  final String rawAttributes;
  final int consumed;
}

final class _HtmlParser {
  _HtmlParser(this.source);
  final String source;
  final List<_NodeBuilder> _nodes = [];
  final List<HtmlAttribute> _attributes = [];
  final List<_Frame> _stack = [];
  final Map<String, List<int>> _positions = {};
  final Map<int, int> _lastChild = {};
  final List<String> _pending = [];
  int? _pendingParent;
  int _rootCount = 0;
  int _firstRoot = -1;
  int _lastRoot = -1;

  HtmlDocument parse() {
    _scan(0);
    _flush();
    return HtmlDocument._(
      List<HtmlNode>.unmodifiable(_nodes.map((node) => node.freeze())),
      List<HtmlAttribute>.unmodifiable(_attributes),
      _rootCount,
      _firstRoot,
    );
  }

  void _scan(int start) {
    var position = start;
    while (position < source.length) {
      final less = source.indexOf('<', position);
      if (less < 0) {
        _addText(_decodeEntities(source.substring(position)));
        return;
      }
      if (less > position) {
        _addText(_decodeEntities(source.substring(position, less)));
      }
      if (source.startsWith('<!--', less)) {
        final end = source.indexOf('-->', less + 4);
        if (end < 0) return;
        position = end + 3;
        continue;
      }
      final tag = _parseTag(less);
      if (tag == null) {
        _addText('<');
        position = less + 1;
        continue;
      }
      position = less + tag.consumed;
      if (!_known.contains(tag.name) ||
          (tag.closing && _empty.contains(tag.name))) {
        continue;
      }
      _handleTag(tag, less, position);
      if (tag.name == 'plaintext' && !tag.closing) return;
      if ((tag.name == 'xmp' || tag.name == 'listing') && !tag.closing) {
        final end = _findRawEnd(tag.name, position);
        if (end == null) {
          _addText(source.substring(position));
          return;
        }
        _addText(source.substring(position, end.$1));
        _flush();
        _closeAt(_stack.length - 1);
        position = end.$2;
      }
    }
  }

  void _handleTag(_Tag tag, int start, int after) {
    final slot = tag.closing
        ? _latest(tag.name)
        : tag.name == 'li'
            ? _latestScoped(const {'li'}, _lists)
            : _terms.contains(tag.name)
                ? _latestScoped(_terms, const {'dl'})
                : _headings.contains(tag.name)
                    ? _latestAny(_headings)
                    : null;
    if (!tag.closing || slot != null) _flush();
    if (slot != null) _closeAt(slot);
    if (tag.closing) return;

    final attrs = tag.name == 'a'
        ? _parseAttributes(tag.rawAttributes)
        : <HtmlAttribute>[];
    final firstAttribute = attrs.isEmpty ? -1 : _attributes.length;
    final nodeIndex = _addNode(
      kind: 'element',
      tag: tag.name,
      text: null,
      firstAttributeIndex: firstAttribute,
      attributeCount: attrs.length,
    );
    _attributes.addAll(attrs);
    if (!_empty.contains(tag.name)) {
      _positions.putIfAbsent(tag.name, () => <int>[]).add(_stack.length);
      _stack.add(_Frame(tag.name, nodeIndex));
    }
    if (tag.name == 'plaintext') {
      _addText(source.substring(after));
      _flush();
    }
  }

  int _parentIndex() => _stack.isEmpty ? -1 : _stack.last.nodeIndex;

  int _addNode({
    required String kind,
    required String? tag,
    required String? text,
    required int firstAttributeIndex,
    required int attributeCount,
  }) {
    final index = _nodes.length;
    final parent = _parentIndex();
    final node = _NodeBuilder(
      kind: kind,
      parentIndex: parent,
      tag: tag,
      text: text,
      firstAttributeIndex: firstAttributeIndex,
      attributeCount: attributeCount,
    );
    _nodes.add(node);
    if (parent < 0) {
      if (_rootCount == 0) {
        _firstRoot = index;
      } else {
        _nodes[_lastRoot].nextSiblingIndex = index;
      }
      _lastRoot = index;
      _rootCount++;
    } else {
      final parentNode = _nodes[parent];
      if (parentNode.firstChildIndex < 0) {
        parentNode.firstChildIndex = index;
      } else {
        _nodes[_lastChild[parent]!].nextSiblingIndex = index;
      }
      _lastChild[parent] = index;
    }
    return index;
  }

  void _addText(String text) {
    if (text.isEmpty) return;
    final parent = _parentIndex();
    if (_pending.isNotEmpty && _pendingParent != parent) _flush();
    _pendingParent = parent;
    _pending.add(text);
  }

  void _flush() {
    if (_pending.isEmpty) return;
    final text = _pending.join();
    _pending.clear();
    _pendingParent = null;
    _addNode(
      kind: 'text',
      tag: null,
      text: text,
      firstAttributeIndex: -1,
      attributeCount: 0,
    );
  }

  int? _latest(String name) {
    final stack = _positions[name];
    return stack == null || stack.isEmpty ? null : stack.last;
  }

  int? _latestAny(Set<String> names) {
    int? found;
    for (final name in names) {
      final value = _latest(name);
      if (value != null && (found == null || value > found)) found = value;
    }
    return found;
  }

  int? _latestScoped(Set<String> names, Set<String> bounds) {
    final match = _latestAny(names);
    final boundary = _latestAny(bounds);
    return match != null && (boundary == null || match > boundary)
        ? match
        : null;
  }

  void _closeAt(int slot) {
    if (slot < 0 || slot >= _stack.length) return;
    while (_stack.length > slot) {
      final removed = _stack.removeLast();
      final positions = _positions[removed.tag]!;
      positions.removeLast();
      if (positions.isEmpty) _positions.remove(removed.tag);
    }
  }

  _Tag? _parseTag(int start) {
    final closing = source.startsWith('</', start);
    final nameStart = start + (closing ? 2 : 1);
    if (nameStart >= source.length ||
        !_isAsciiLetter(source.codeUnitAt(nameStart))) {
      return null;
    }
    var i = nameStart + 1;
    while (i < source.length && _isNameUnit(source.codeUnitAt(i))) {
      i++;
    }
    final name = _asciiLower(source.substring(nameStart, i));
    if (i < source.length && source.codeUnitAt(i) == 0x3e) {
      return _Tag(closing, name, '', i + 1 - start);
    }
    if (i >= source.length || !_space.contains(source.codeUnitAt(i)))
      return null;
    final attrStart = i;
    int? quote;
    for (; i < source.length; i++) {
      final unit = source.codeUnitAt(i);
      if (quote != null) {
        if (unit == 0x3c) return null;
        if (unit == quote) quote = null;
      } else if (unit == 0x3e) {
        return _Tag(
          closing,
          name,
          source.substring(attrStart, i),
          i + 1 - start,
        );
      } else if (unit == 0x3c) {
        return null;
      } else if (unit == 0x27 || unit == 0x22) {
        quote = unit;
      }
    }
    return null;
  }

  List<HtmlAttribute> _parseAttributes(String raw) {
    final output = <HtmlAttribute>[];
    final seen = <String>{};
    var i = 0;
    while (i < raw.length) {
      final beforeSpace = i;
      i = _skipSpace(raw, i);
      if (i == beforeSpace ||
          i >= raw.length ||
          !_isAsciiLetter(raw.codeUnitAt(i))) {
        break;
      }
      final start = i++;
      while (i < raw.length && _isNameUnit(raw.codeUnitAt(i))) {
        i++;
      }
      final name = _asciiLower(raw.substring(start, i));
      final afterName = i;
      final equalProbe = _skipSpace(raw, i);
      String? value;
      if (equalProbe < raw.length && raw.codeUnitAt(equalProbe) == 0x3d) {
        final valueStart = afterName;
        final startValue = _skipSpace(raw, equalProbe + 1);
        final result = _attributeValue(raw, startValue);
        value = result.$1;
        i = result.$1 == null ? valueStart : result.$2;
      } else {
        i = afterName;
      }
      if (const {'name', 'href', 'type'}.contains(name) && seen.add(name)) {
        output.add(
          HtmlAttribute(
            name: name,
            value: value == null ? null : _decodeEntities(value),
          ),
        );
      }
      if (i <= start) break;
    }
    return output;
  }

  (String?, int) _attributeValue(String raw, int start) {
    if (start >= raw.length) return (null, start);
    final first = raw.codeUnitAt(start);
    if (first == 0x27 || first == 0x22) {
      for (var i = start + 1; i < raw.length; i++) {
        final unit = raw.codeUnitAt(i);
        if (unit == 0x3c) return (null, i);
        if (unit == first) return (raw.substring(start + 1, i), i + 1);
      }
      return (null, raw.length);
    }
    var i = start;
    while (i < raw.length) {
      final unit = raw.codeUnitAt(i);
      if (_space.contains(unit) ||
          unit == 0x27 ||
          unit == 0x22 ||
          unit == 0x3d ||
          unit == 0x3c ||
          unit == 0x3e) break;
      i++;
    }
    return i == start ? (null, start) : (raw.substring(start, i), i);
  }

  (int, int)? _findRawEnd(String name, int start) {
    for (var i = start; i + name.length + 3 <= source.length; i++) {
      if (source.codeUnitAt(i) != 0x3c || source.codeUnitAt(i + 1) != 0x2f)
        continue;
      var matches = true;
      for (var j = 0; j < name.length; j++) {
        var unit = source.codeUnitAt(i + 2 + j);
        if (unit >= 0x41 && unit <= 0x5a) unit += 0x20;
        if (unit != name.codeUnitAt(j)) {
          matches = false;
          break;
        }
      }
      if (matches && source.codeUnitAt(i + 2 + name.length) == 0x3e) {
        return (i, i + name.length + 3);
      }
    }
    return null;
  }
}

bool _isAsciiLetter(int unit) =>
    (unit >= 0x41 && unit <= 0x5a) || (unit >= 0x61 && unit <= 0x7a);

bool _isNameUnit(int unit) =>
    _isAsciiLetter(unit) || (unit >= 0x30 && unit <= 0x39) || unit == 0x2d;

int _skipSpace(String source, int start) {
  var i = start;
  while (i < source.length && _space.contains(source.codeUnitAt(i))) {
    i++;
  }
  return i;
}

String _asciiLower(String source) {
  final units = List<int>.of(source.codeUnits);
  for (var i = 0; i < units.length; i++) {
    if (units[i] >= 0x41 && units[i] <= 0x5a) units[i] += 0x20;
  }
  return String.fromCharCodes(units);
}

String _decodeEntities(String source) {
  if (!source.contains('&')) return source;
  final out = StringBuffer();
  var i = 0;
  while (i < source.length) {
    if (source.startsWith('&lt;', i)) {
      out.write('<');
      i += 4;
    } else if (source.startsWith('&gt;', i)) {
      out.write('>');
      i += 4;
    } else if (source.startsWith('&amp;', i)) {
      out.write('&');
      i += 5;
    } else {
      out.writeCharCode(source.codeUnitAt(i));
      i++;
    }
  }
  return out.toString();
}
