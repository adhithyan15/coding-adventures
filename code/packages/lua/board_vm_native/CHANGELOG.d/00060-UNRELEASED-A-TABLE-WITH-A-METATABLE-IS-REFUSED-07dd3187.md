## Unreleased: a table with a metatable is refused

### Changed

- A table argument that has a metatable is refused (`a plain table is
  expected`) rather than read without its `__index`. Results are built raw.
