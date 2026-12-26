### Added

- `text up to` (`NodeKind::ScanUpTo`, SAFEX20 §4.7): consume up to the first
  position where one of a set of literal stops begins, optionally including
  the stop. An Aho-Corasick automaton reads ahead once per stop set and call;
  there is no repeat and no rescan.
- `SFX-PRIM-004` for stops that are a prefix of, or occur inside, another.
- The ambiguity check reads each scan written out as its automaton and carries
  "a stop begins here" forward over the text, so it judges `text up to` by what
  it matches. A written-out form past `max_instructions` is not analysed
  (`SFX-LIM-007`).
- Tests: the pattern against the same pattern without `text up to` (8,000
  seeded cases, with a naive-matcher control), the check against brute force
  (3,000 cases), and hostile 1 MiB inputs.

Anchored stops are not implemented.
