- NULL after `<` now reconsumes through data-state recovery, preserving both
  `invalid-first-character-of-tag-name` and `unexpected-null-character`
  diagnostics while emitting `<` followed by U+FFFD.
