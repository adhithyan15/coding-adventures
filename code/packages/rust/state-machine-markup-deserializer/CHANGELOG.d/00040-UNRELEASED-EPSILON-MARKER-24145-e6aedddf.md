## Unreleased epsilon moves are not an event name (#24145)

### Security

- `on = "epsilon"` is now the event named `epsilon`, as in JSON. It used to
  become an epsilon move, which widened an NFA or PDA that has such an event.

### Changed

- **Breaking:** an epsilon move is `epsilon = true` (or no `on`). A document
  that writes `on = "epsilon"` without `epsilon` in its alphabet is refused
  with `LegacyEpsilonSpelling`, which names the new form.
- **Accepted gap, not fail-closed:** an old document that declares `epsilon` in
  its alphabet and used `on = "epsilon"` to mean an epsilon move is now read as
  the literal event. This cannot be detected. On inputs containing the symbol
  `epsilon`, such a machine can accept strings it used to reject. No committed
  file is affected.
- New errors `ConflictingEpsilon` and `LegacyEpsilonSpelling`.
- A `matcher` on a DFA, NFA or PDA transition is refused with
  `MatcherOnNonTransducer`, in TOML and JSON. Those machines read `on` alone, so
  a `matcher` without it loaded as an epsilon move and accepted input the
  author asked the machine to consume.
