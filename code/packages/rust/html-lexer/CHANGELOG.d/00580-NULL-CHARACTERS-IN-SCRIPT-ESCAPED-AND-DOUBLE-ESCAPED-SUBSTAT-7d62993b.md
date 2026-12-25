- NULL characters in script escaped and double-escaped substates now recover
  with `unexpected-null-character` and append U+FFFD while preserving their
  dash-sensitive state transitions.
