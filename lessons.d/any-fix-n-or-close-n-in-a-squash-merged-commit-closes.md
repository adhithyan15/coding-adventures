---
category: Repo policy / workflow reminders
---

# Any "fix #N" or "close #N" in a squash-merged commit closes N, even mid-sentence

A commit on #22536 explained a test change as "This is the same fix #22529
carries". The PR was squash-merged, so that sentence became part of the commit
on `main`. GitHub reads `fix #22529` as a closing keyword wherever it appears:
in prose, mid-sentence, after other words, in a commit body as well as in a PR
description. It closed the open PR #22529 and switched off its auto-merge.
Nothing on its branch was lost, but the PR needed a person to reopen it.

The keywords are `close`, `closes`, `closed`, `fix`, `fixes`, `fixed`,
`resolve`, `resolves` and `resolved`, followed by an optional colon and a
reference to an issue or pull request. The match ignores case. A PR reference
is closed exactly like an issue reference.

### Rule

- In commit messages and PR bodies, mention another issue or PR as
  "the same change as #N", "see #N", "part of #N" or "as in #N". Never put a
  keyword directly before the number unless you mean to close it.
- Use a closing keyword only for the one issue this change completes.
- Before pushing, scan the branch for unintended closes:

```bash
git log --format=%B origin/main..HEAD |
  grep -niE '\b(close[sd]?|fix(e[sd])?|resolve[sd]?)\b:? *([a-z0-9_.-]+/[a-z0-9_.-]+)?#[0-9]+'
```

Every line it prints should be an issue this change is meant to close.
