## Unreleased

- Security (CWE-407): `replaceChildren` and `setText` removed children one at
  a time, searching and shifting the list each time: 99,990 children took 6 s
  to move. Each list is now rebuilt once. `control.childListWork()` counts the
  entries visited, for tests.
