---
category: Repo policy / workflow reminders
---

# Sparse pattern generation must use real line breaks and a bounded pattern set

- category: Repo policy / workflow reminders

When creating Git's `--stdin` sparse pattern file, write actual newline characters and check `wc -l` plus the first few literal lines before applying it. A Python string that writes `\\n` creates one giant pattern, not newline-separated patterns. Thousands of exact per-target patterns can also make Git spend minutes matching against a large index. For this repository's CI-sized worktrees, use the established three-line set exactly:

```text
/*
!/code/learning/human-languages/
/code/learning/human-languages/_fonts/
```

Run `git sparse-checkout set --no-cone --stdin` from the target worktree and wait for it to exit before `git read-tree -mu HEAD`. Then verify the pattern file, expected source paths, clean index/worktree diffs, and inode headroom. Do not kill an in-progress index operation or manually remove `.git/index.lock`.
