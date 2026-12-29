---
category: CI & GitHub Actions
---

# A trigger is not a ref guard: every release write job must say which ref may publish

Several release write jobs relied on their trigger alone.
`workflow_dispatch` runs on whatever branch the person picks, so
`release-engram.yml` would have released any branch head, and
`publish_github_release.py` would have overwritten an existing release with
`--clobber`. A tag can be pushed to a commit that never merged, and the tag
lanes built and published it.

What to do:

- Put the ref condition in the write job's own `if:`. A check in an earlier
  job is one edit of `needs:` away from not applying.
- Tag lanes: a first job fetches `+refs/heads/main:refs/remotes/origin/main`
  and requires `git merge-base --is-ancestor "$GITHUB_SHA"` before anything
  from the repository runs, and every other job `needs` it.
- Dispatch lanes: create the tag through the refs API (it refuses an existing
  ref), read it back, then `gh release create --verify-tag`. `--target` is
  silently ignored when the tag already exists.
- `code/scripts/tests/test_release_ref_guards.py` enforces this and refuses a
  workflow it cannot classify. A new release lane must fit one of its two
  shapes.

A `needs:` edge only holds while the dependent job keeps its implicit
`success()`. Any status function in its `if:` removes it, in any letter case
(`${{ success() || true }}`, `Always()`, `!success()`), so the test allows
only known `if:` forms rather than hunting for bad ones. It also finds lanes
by the write access they hold, not only by file name.

These guards live in the workflow file, so someone who can edit the file on a
branch can remove them there. Only protected deployment environments, set up
in repository settings, stop that.

Write access is not the only way to publish (#24159). A registry token or a
`secrets: inherit` call releases things under `contents: read`, so the test
counts secrets too, case and `secrets['X']` form included, and each file it
skips has its write scopes and secret names written down (`RECORDED`), so new
authority shows up in review. It reads YAML strictly: `safe_load` keeps the
last of two equal keys without a word. A main-branch lane has the same tag race
as a dispatch lane (#24157): `--target` is not a guard there either.
