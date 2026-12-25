- NULL characters in comments and bogus comments now recover with
  `unexpected-null-character` and append U+FFFD while preserving pending comment
  dashes.
