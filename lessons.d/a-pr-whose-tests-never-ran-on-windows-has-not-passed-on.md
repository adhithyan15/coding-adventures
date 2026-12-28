---
category: CI & GitHub Actions
---

# A PR whose tests never ran on Windows has not passed on Windows

#21857 (TypeScript gitexec) and #21868 (Perl GitExec) merged green, but
their `build (windows-2025)` job never built the build-tool programs. The
Windows build only runs packages the diff marks as affected, and the CI
gate counted that skip as a pass. The first PR to touch build-tool files
afterwards (#21776) inherited six Windows failures it did not cause:

- paths joined with `\` where a ratchet expected `/`;
- a test comparing `fs.realpathSync` (keeps 8.3 names such as `RUNNER~1`)
  with production's `fs.realpathSync.native`;
- a git graft cycle whose resolution depended on commit timestamps;
- and a real production bug: native Windows Perl cannot `select()` a pipe,
  so every git call ran to its deadline (the module even documented this
  as a "known gap" on the assumption that Windows CI never ran it).

What to do differently:

- When a change adds platform-specific code (a `MSWin32`/`win32` branch,
  path handling, process spawning), check that the Windows job actually
  built the package, not just that the gate is green. If it was skipped,
  say so in the PR, or make the package affected on purpose.
- Do not write "CI does not run this on Windows" in code as a reason to
  leave a gap: the next diff that touches the package makes CI run it.
- In tests, build expected paths the same way production does (same
  realpath flavour, `/`-normalized relative paths), and never let a test's
  outcome hinge on two commits sharing a timestamp.
