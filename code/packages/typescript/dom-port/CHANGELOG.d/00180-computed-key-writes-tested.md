## Unreleased

- Tests (CWE-1321): every computed-key write is listed and exercised with
  `__proto__`, `constructor` and `prototype`; each is on a null-prototype
  object with a key from a fixed list.
