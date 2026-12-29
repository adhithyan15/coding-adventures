### Added

- `after`, `not after`, `before`, `not before` (`NodeKind::Context`): bounded
  windows of at most `max_context_chars` (256) characters. New diagnostic
  `SFX-IR-003` for what a window may not hold.
- Word boundaries (`PositionKind::WordBoundary`, `NotWordBoundary`) over the
  fixed ASCII word set `0-9 A-Z _ a-z`.
- The ambiguity check tells word characters apart. It takes every window to
  pass, and refuses as not analysed a pattern whose witness a window forbids.
- Tests: matches and the check against brute force (6,000 seeded cases), `\b`
  and `\B` against the `regex` crate (8,000 texts), edges, line breaks,
  multi-byte characters and the longest window.

### Changed

- `NotInM1::Context` is gone.
