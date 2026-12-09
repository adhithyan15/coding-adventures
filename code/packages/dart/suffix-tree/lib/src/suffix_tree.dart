// SPDX-License-Identifier: Apache-2.0
//
// Suffix-indexed substring search over char sequences.
//
// All positions and lengths count Unicode scalar values,
// matching the reference `char` indexing. Lone surrogates
// are unrepresentable as the reference `&str` inputs, so
// every entry point rejects them instead of silently
// substituting a replacement character.

/// One suffix-tree node: an optional suffix index plus
/// ordered children.
final class SuffixTreeNode {
  SuffixTreeNode({this.suffixIndex}) : children = [];

  /// The suffix index, when this node terminates a suffix.
  int? suffixIndex;

  /// The ordered children.
  final List<SuffixTreeNode> children;

  @override
  bool operator ==(Object other) =>
      other is SuffixTreeNode &&
      other.suffixIndex == suffixIndex &&
      _nodesEqual(other.children, children);

  @override
  int get hashCode => Object.hash(
        suffixIndex,
        Object.hashAll(children),
      );
}

bool _nodesEqual(List<SuffixTreeNode> a, List<SuffixTreeNode> b) {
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

/// One suffix-indexed text with substring queries.
final class SuffixTree {
  SuffixTree._(this._text, this._root);

  /// Index every suffix start of [text].
  factory SuffixTree.build(String text) {
    final runes = _scalars(text, 'text');
    final root = SuffixTreeNode();
    for (var index = 0; index < runes.length; index++) {
      root.children.add(SuffixTreeNode(suffixIndex: index));
    }
    return SuffixTree._(text, root);
  }

  /// Build through the Ukkonen entry point (identical to
  /// [build] in the reference skeleton).
  factory SuffixTree.buildUkkonen(String text) => SuffixTree.build(text);

  final String _text;
  final SuffixTreeNode _root;

  /// Return all start positions of [pattern], overlaps included.
  ///
  /// An empty pattern matches at every position including
  /// one past the final scalar.
  List<int> search(String pattern) =>
      _searchPositions(_scalars(_text, 'text'), _scalars(pattern, 'pattern'));

  /// Count the occurrences of [pattern].
  int countOccurrences(String pattern) => search(pattern).length;

  /// Return the longest substring occurring at least twice
  /// (first maximal pair wins ties).
  String longestRepeatedSubstring() =>
      _longestRepeatedSubstringIn(_scalars(_text, 'text'));

  /// Return every suffix in start order.
  List<String> allSuffixes() => [
        for (final suffix in _allSuffixesIn(_scalars(_text, 'text')))
          String.fromCharCodes(suffix)
      ];

  /// Return one plus the indexed suffix-start count.
  int nodeCount() => 1 + _root.children.length;

  // The root is built deterministically from the text and is
  // unreachable outside construction, so comparing the text
  // compares the whole value.
  @override
  bool operator ==(Object other) => other is SuffixTree && other._text == _text;

  @override
  int get hashCode => _text.hashCode;
}

/// Return the longest substring shared by [s1] and [s2]
/// (first maximal alignment wins ties).
String longestCommonSubstring(String s1, String s2) {
  final a = _scalars(s1, 's1');
  final b = _scalars(s2, 's2');
  if (a.isEmpty || b.isEmpty) {
    return '';
  }
  final dp = List.generate(a.length + 1, (_) => List.filled(b.length + 1, 0));
  var bestLength = 0;
  var bestEnd = 0;
  for (var i = 1; i <= a.length; i++) {
    for (var j = 1; j <= b.length; j++) {
      if (a[i - 1] == b[j - 1]) {
        dp[i][j] = dp[i - 1][j - 1] + 1;
        if (dp[i][j] > bestLength) {
          bestLength = dp[i][j];
          bestEnd = i;
        }
      }
    }
  }
  return String.fromCharCodes(a.sublist(bestEnd - bestLength, bestEnd));
}

List<int> _searchPositions(List<int> text, List<int> pattern) {
  if (pattern.isEmpty) {
    return [for (var i = 0; i <= text.length; i++) i];
  }
  if (pattern.length > text.length) {
    return [];
  }

  final positions = <int>[];
  for (var start = 0; start <= text.length - pattern.length; start++) {
    var match = true;
    for (var i = 0; i < pattern.length; i++) {
      if (text[start + i] != pattern[i]) {
        match = false;
        break;
      }
    }
    if (match) {
      positions.add(start);
    }
  }
  return positions;
}

String _longestRepeatedSubstringIn(List<int> text) {
  final suffixes = _allSuffixesIn(text);
  var best = <int>[];
  for (var i = 0; i < suffixes.length; i++) {
    for (var j = i + 1; j < suffixes.length; j++) {
      final prefix = _commonPrefix(suffixes[i], suffixes[j]);
      if (prefix.length > best.length) {
        best = prefix;
      }
    }
  }
  return String.fromCharCodes(best);
}

List<int> _commonPrefix(List<int> a, List<int> b) {
  final out = <int>[];
  final shared = a.length < b.length ? a.length : b.length;
  for (var i = 0; i < shared; i++) {
    if (a[i] != b[i]) {
      break;
    }
    out.add(a[i]);
  }
  return out;
}

List<List<int>> _allSuffixesIn(List<int> text) =>
    [for (var start = 0; start < text.length; start++) text.sublist(start)];

/// Decode scalar values, rejecting the lone surrogates the
/// reference `&str` inputs cannot express.
List<int> _scalars(String text, String name) {
  final codeUnits = text.codeUnits;
  final runes = <int>[];
  for (var i = 0; i < codeUnits.length; i++) {
    final unit = codeUnits[i];
    if (unit & 0xf800 != 0xd800) {
      runes.add(unit);
      continue;
    }
    if (unit <= 0xdbff &&
        i + 1 < codeUnits.length &&
        codeUnits[i + 1] & 0xfc00 == 0xdc00) {
      runes.add(0x10000 + ((unit & 0x3ff) << 10) + (codeUnits[i + 1] & 0x3ff));
      i++;
      continue;
    }
    throw ArgumentError.value(
      text,
      name,
      'must not contain lone surrogates',
    );
  }
  return runes;
}
