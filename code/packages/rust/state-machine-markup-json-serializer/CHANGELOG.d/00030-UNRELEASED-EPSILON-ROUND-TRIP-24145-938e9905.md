## Unreleased epsilon round-trip test (#24145)

### Added

- A test that a JSON round trip keeps epsilon moves and an event named
  `epsilon` apart. Output for epsilon moves is unchanged.

### Security

- `matcher` is written for transducers only. A DFA, NFA or PDA definition that
  carries one is invalid; it is written with `"on": ""`, so that reading it
  fails instead of the edge becoming an epsilon move.
