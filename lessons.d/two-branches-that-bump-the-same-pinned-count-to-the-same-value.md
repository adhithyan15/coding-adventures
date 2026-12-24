---
category: Repo policy / workflow reminders
---

# Two branches that bump the same pinned count to the same value merge without a conflict and lose one increment

`code/scripts/tests/test_typescript_tsconfig_portability.py` pins totals such
as `self.assertEqual(summary.locked_compilers, N)`, with one `# +1: <package>`
comment per increment above it. A branch that adds a package bumps the number.

On `claude/repo-owned-dom`, dom-port raised `locked_compilers` from 562 to
563. Meanwhile `main` added `directed-graph-test-cli` and also raised it from
562 to 563. Both sides changed the line to the same text, so `git merge` took
563 without reporting a conflict. Only the comment lines conflicted, because
they differed. Resolving just the comment hunk would have left 563 where two
packages had each added one: the true value was 564. Git can't tell "both
added one" from "both made the same change".

## What to do

- When a merge touches a pinned count, compare all three versions, not just
  the conflict hunks:

  ```bash
  B=$(git merge-base HEAD origin/main)
  for r in HEAD origin/main "$B"; do
    git show "$r:<file>" | grep -n "assertEqual(summary\."
  done
  ```

  The merged value is `base + (ours - base) + (theirs - base)`.
- A conflict in the `# +1:` comment lines alone is the warning sign: the count
  below them merged cleanly and is probably short by one.
- Then run the test itself. It counts the real projects, so it proves the
  number rather than trusting the arithmetic.
