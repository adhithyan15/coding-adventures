## Unreleased

- `BUILD` and `BUILD_windows` now run the CI-S16 monkey-patch policy
  scoped to this package (issue #21974), so the ban is enforced at
  package level instead of only in the repo-wide metadata job. The
  runner entry's two tracked entries stay: both are the single
  `sys.argv = [rest[1], *rest[2:]]` assignment that sets up the
  isolated `exec -m` run, which is the VER04i isolation mechanism
  itself, not a patch to remove. No behaviour change.
