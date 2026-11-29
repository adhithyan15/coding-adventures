---
category: Dart
---

# Dart String codeUnits is not a mutable buffer

`String.codeUnits` returns a fixed, unmodifiable list. Do not lowercase or
otherwise transform it in place; make a mutable copy (or write into a fresh
buffer) before editing code units. An uppercase tag can otherwise fail at
runtime even when static analysis accepts the assignment.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
