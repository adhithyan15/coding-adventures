## Unreleased - gitexec tests on Windows

- Tests only. `which git` compares against `fs.realpathSync.native` (what
  `resolveGit` returns), not the JS realpath that keeps 8.3 short names.
- The ratchet's offender keys use forward slashes on every platform.
- The graft negative control now grafts both ways (`base` onto `X`, `X` onto
  `base`'s old parent) so base and X are not each other's ancestors; git
  walked that cycle by commit date and so depended on commit timing.

