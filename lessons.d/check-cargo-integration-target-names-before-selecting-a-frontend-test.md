---
category: Testing & coverage
---

# Check Cargo integration target names before selecting a frontend test

A local compatibility check selected `--test integration` for SafeX frontend
packages without checking their actual targets. Cargo refused the invocation
before running tests. This was a command-selection failure, not a frontend
regression. Run the packages' complete tests, or inspect Cargo metadata and
select exact declared test names. Do not infer a common target name from
another package or call an unexecuted check passed.
