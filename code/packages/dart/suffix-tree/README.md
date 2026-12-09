# coding_adventures_suffix_tree (Dart)

Suffix-indexed substring search over char sequences:
positional search with overlaps, occurrence counts, longest
repeated and common substrings, and suffix listings. The
Dart lane of the Rust `suffix-tree` crate.

```dart
final tree = SuffixTree.build('banana');
final hits = tree.search('ana'); // [1, 3]
```

## API

- [SuffixTree] — the indexed text (`build`,
  `buildUkkonen`, `search`, `countOccurrences`,
  `longestRepeatedSubstring`, `allSuffixes`, `nodeCount`).
- [SuffixTreeNode] — one index node (`suffixIndex`,
  `children`).
- [longestCommonSubstring] — the shared-substring query
  over two texts.

Porting notes: all positions count Unicode scalar values
(decoded explicitly, astral-safe); lone surrogates are
unrepresentable as the reference `&str` inputs, so every
entry point rejects them with [ArgumentError] instead of
substituting silently; the delegating free-function twins
are not ported (methods and factories carry the same
behavior); value renderings are not mirrored (unpinned,
size-dependent, and string-escape-table-dependent).
