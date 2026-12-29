### Fixed — Pomsky exact-count category for numbers outside braces

- In a source the parser rejects, a zero-led or over-limit number is `Syntax`
  only when it directly follows `{`. `U+0041`, `U+300`, `::0`, bare `0` and
  `'a' 0` are now `NotImplemented`. All were refused before and still are.
