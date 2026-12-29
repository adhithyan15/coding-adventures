## Unreleased

### Fixed

- `border` expands to the four side shorthands, so a side longhand with higher
  priority or later order is no longer overridden (#23128).
- Escapes in `content` strings and `counters()` separators are decoded once,
  so `"a\"b"` renders `a"b`.
