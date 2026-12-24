---
category: CI & GitHub Actions
---

# Node coverage passes at 100 percent when the include pattern matches no file

**What happened.** On Node 22.23.5, running the tests with
`--test-coverage-include=nomatch/**` and `--test-coverage-lines=95
--test-coverage-branches=95` printed an empty coverage table, `all files |
100.00`, and exited 0. A typo in the pattern, or a moved package, silently
turns the gate off. A source file that no test loads is also left out of the
table rather than counted as 0 %.

**Fix.** Load the package's entry point before the tests (`--import`), and add a
second test reporter that reads the `test:coverage` event and throws unless
every source file is listed. Take the list from the
package's explicit source list, and check that list against `src/` in the
package's BUILD (`code/scripts/check_source_list.py`): a new file nothing
imports is otherwise invisible to both.

**Next time.** When gating coverage, run the negative control where the include
pattern matches nothing, not only the one with uncovered code.
