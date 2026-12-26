## Unreleased

- Breaking, before first release (CWE-20): `parseSelector`, `matches`,
  `Matchable` and `SelectorList` are no longer exported. They trust their
  arguments (`matches` could loop on a cyclic parent chain). The unused
  `matches` is removed; select through the port.
