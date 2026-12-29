---
category: Testing & coverage
---

# A test failure is only pre-existing if the same tests fail on origin/main

While merging the Board VM V2 branches, 13 failing `board-vm-browser` tests
were handed on as "known pre-existing failures, acceptable". Nobody had run
them on origin/main, where all 40 of the crate's tests pass. A `git bisect`
put the first failure at e13467985b (check the instruction budget only where a
program can go backwards), a commit of the same unmerged stack. So they were
failures this stack would bring to main: deliberate ones, recorded in PF47b 8.2
and issue #24179 as waiting for an owner decision, but that reason did not
travel with the label.

The number was wrong too. There are 15: 13 unit tests and 2 in
`tests/native_behavior.rs`. `cargo test` stops at the first failing test
target, so a run without `--no-fail-fast` never reaches the integration tests.

What to do:

- Before calling a failure pre-existing, run the same test on origin/main (or
  on the merge base). "It failed before my change" only means it is older than
  the last commit, not that main has it.
- Count with `cargo test --no-fail-fast`.
- When a failure is carried on purpose, hand on the failing test names and the
  issue that tracks them, not a count. A count cannot show that a sixteenth
  failure has joined.
- A stack with such failures cannot merge to main until they are resolved;
  say that wherever the failures are listed.
