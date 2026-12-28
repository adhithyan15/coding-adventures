## 0.1.2 - close two holes in the gate

- The coverage guard now lists the package's `src/` on disk instead of a
  hand-written list, so a source file nothing imports fails the run.
- The test pattern is quoted and recursive: tests in subdirectories of
  `tests/` run too.
