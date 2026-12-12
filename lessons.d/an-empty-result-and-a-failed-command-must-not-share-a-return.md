---
category: CI & GitHub Actions
---

# An empty result and a failed command must not share a return value

The Go build tool's change detection, `gitdiff.GetChangedFilesWithStatus`,
returned `nil, nil` both when `git diff` failed and when the diff was
genuinely empty. The caller in `main.go` tested only `len(changedFiles) > 0`;
everything else took the `Git diff unavailable — falling back to hash-based
cache` branch. On a fresh CI runner the hash cache is empty, so that fallback
selects every package.

It surfaced on 2026-12-09. A pull request's change landed on main through
another pull request first; once the branch was merged up, its tree equalled
main and GitHub showed 0 changed files. The detect job logged
`Discovered 6362 packages`, `Git diff unavailable — falling back to
hash-based cache`, and a 6362-package plan with `pr_sharded=false`. The three
`build (ubuntu/macos/windows)` jobs then ran for 3-4+ hours where comparable
pull requests took 2-45 minutes. The pull request that changed *nothing* was
the most expensive one that day.

The conflation was deliberate, and documented: a test pinned "an empty diff
must look exactly like no answer", because the caller's length check would
otherwise have made `-emit-plan`'s per-platform overrides say "build nothing"
while the top level said "build everything". That was a real inconsistency,
but the fix chosen for it, making the two outcomes identical, removed the only
information that could have told them apart. Consistency was bought by
treating the common, cheap case as the rare, expensive one.

### The fix

- Return the failure separately: `([]string, ChangeStatuses, error)`. An empty
  diff is `([]string{}, ChangeStatuses{}, nil)`; a failure is
  `(nil, nil, err)` with Git's stderr in the error.
- The caller branches on the error, not the length. An empty diff goes through
  normal selection and ends in `nothing to build`; the top level and every
  platform override agree on `[]`.
- The conservative fallback stays for a real failure, but is loud: an `ERROR:`
  line and a GitHub Actions `::warning::`, because a silent build-everything
  looks exactly like a very large change.
- Undecodable output is an error too, including stray empty fields, so garbage
  cannot read as "nothing changed".

### What to do differently

- When a function wraps a command that can fail, give failure its own channel
  (an error, an `ok` flag, an option type). Never encode it as an empty
  collection, and never let the caller infer it from `len(...) == 0`.
- When a fallback is expensive (rebuild everything, re-download everything),
  make taking it loud, and make sure only the case it exists for can reach it.
  Write the test for the *empty* input, not only the failure.
- If two callers disagree about how to read an ambiguous value, fix the
  ambiguity, not the disagreement.
