# Tell an empty Git diff from a failed one

Change detection could not tell "nothing changed" from "Git failed".
`gitdiff.GetChangedFilesWithStatus` returned `nil, nil` for both, and `run()`
tested only `len(changedFiles) > 0`, so a successful empty diff took the
`Git diff unavailable — falling back to hash-based cache` branch. On a fresh CI
runner that cache is empty, so the plan selected every package. Observed on a
pull request whose tree became identical to main after another pull request
landed the same change: the detect job planned all 6362 packages
(`pr_sharded=false`) and the three `build (ubuntu/macos/windows)` jobs ran for
3-4+ hours instead of minutes.

- `gitdiff.GetChangedFilesWithStatus` now returns `(files, statuses, err)` and
  `gitdiff.GetChangedFiles` returns `(files, err)`. An empty diff is
  `([]string{}, ChangeStatuses{}, nil)`; a failure is `(nil, nil, err)`, and
  the error carries Git's own stderr (bounded to 512 bytes) for both the
  three-dot and two-dot attempts.
- Both `git diff --name-status` invocations now close their revisions with
  `--`, as spec 12 (Change Detection) requires, so a committed file named like
  a revision cannot make Git refuse to answer and force the fallback.
- `parseNameStatus` returns an error for undecodable output instead of
  `nil, nil`. Empty output is an empty diff. An empty field anywhere but the
  final one (`"\x00\x00"`, a stray NUL between records) is now undecodable
  rather than silently skipped, so garbage cannot read as "nothing changed".
- `run()` sends an empty diff through normal selection, which ends in
  `Git diff: no package files changed — nothing to build`; `-emit-plan` writes
  `affected_packages: []` at the top level and in every platform override.
- The hash-cache fallback is kept only for a real Git failure, which is now
  loud: an `ERROR: Git diff against <base> failed: <reason>` line on stderr
  and, under GitHub Actions, a `::warning::` annotation on stdout (escaped so
  Git's stderr cannot inject a second workflow command).
- Every caller of `GetChangedFiles` (the fixture CI-selection tests) now fails
  the test on a Git error through a `mustChangedFiles` helper.
- New tests: `TestEmptyGitDiffEmitsAnEmptyPlan`,
  `TestFailedGitDiffFallsBackLoudly`,
  `TestFailedGitDiffWithoutActionsHasNoAnnotation`,
  `TestGitDiffFailureAnnotationIsOneEscapedLine`,
  `TestParseNameStatusEmptyOutputIsAnEmptyDiff`,
  `TestParseNameStatusRejectsUndecodableOutput` and
  `TestGetChangedFilesWithStatusOutsideARepositoryFails`.

Specs: `12-build-system.md` (Change Detection) now requires keeping an empty
diff apart from a failed one; `build-plan-v1.md` states that an empty diff is `[]`, not
"git diff unavailable"; `build-tool-site-inputs.md` §11.1's Go status note is
updated (failure detection complies; the fallback behaviour for active sites
is still a pre-activation item).
