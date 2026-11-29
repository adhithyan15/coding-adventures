---
category: Dart
---

# Dart String codeUnits is not a mutable buffer

`String.codeUnits` returns a fixed, unmodifiable list. Do not lowercase or
otherwise transform it in place; make a mutable copy (or write into a fresh
buffer) before editing code units. The historical-web assurance suite exposed
this when an uppercase HTML tag threw during ASCII folding, although static
analysis accepted the indexed assignment. Copy with `List<int>.of` before
folding so case-insensitive tags and attributes work at runtime.
