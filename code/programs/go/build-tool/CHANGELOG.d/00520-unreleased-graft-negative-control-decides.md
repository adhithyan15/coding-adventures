## Unreleased

### Tests

- `TestGraftsCannotHideCommittedChanges` (internal/gitdiff) lets its negative
  control decide whether there is an attack to show (#22505). Plain
  `git diff base...HEAD` is run against the planted `.git/info/grafts`:
  - Fooled (only `x.txt`): the graft hid `ci.yml`, and the hardened answer
    must still list both files and require a full rebuild, as before.
  - Honest (both files): this git did not apply the graft. The macOS
    runner's git 2.56.1 did this, and the test failed there with "the graft
    did not hide ci.yml". The hardened answer is still checked, and then the
    test SKIPs visibly.
  - Anything else fails.

  On Linux the control is still fooled. With `GIT_GRAFT_FILE` removed from
  `gitexec`, the test still fails (checked by hand).
