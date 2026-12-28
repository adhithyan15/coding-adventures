## Unreleased epsilon moves are not an event name (#24145)

### Security

- `on = "epsilon"` is now the event named `epsilon`, as in JSON. It used to
  become an epsilon move, which widened an NFA or PDA that has such an event.

### Changed

- **Breaking:** an epsilon move is `epsilon = true` (or no `on`). A document
  that writes `on = "epsilon"` without `epsilon` in its alphabet is refused
  with `LegacyEpsilonSpelling`, which names the new form. One that does declare
  the symbol is read as using that event.
- New errors `ConflictingEpsilon` and `LegacyEpsilonSpelling`.
