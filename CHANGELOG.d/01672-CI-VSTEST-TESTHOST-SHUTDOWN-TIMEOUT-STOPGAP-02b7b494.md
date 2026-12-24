### CI: give the .NET test host 30 s to exit so coverlet's hits survive (#22497)

- `.github/workflows/ci.yml`: the `build` job sets
  `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT: "30000"`. vstest waits this many
  milliseconds (100 by default) for the test host to exit before killing it.
  coverlet.msbuild writes its hits file at process exit, so a kill that wins
  loses the hits and coverage reads 0% ("below the specified 80" with every
  test passing). Job-wide, so every OS row and all ~230 .NET BUILDs get it
  with no package BUILD edits. This is a stopgap: our own .NET coverage tool is
  being specified, and the in-process collector switch was deliberately not
  taken, so the project files change once.
- Build tool report: a FAILED package whose coverlet table reads 0% line and
  0% method in every module (or whose log says `Hits file … not found`) gets
  a `COVERAGE NOT COLLECTED` line under its `--- FAILED:` header, plus an
  `::error` annotation on GitHub Actions. The package still fails.
- `code/scripts/tests/test_ci_vstest_shutdown_timeout.py` (registered in
  `portfolio_checks.d/`) pins the variable on every job that runs .NET tests,
  with negative controls.
- Lesson: `lessons.d/coverlet-msbuild-flushes-hits-at-process-exit-and-vstest-s-shutdown-timeout.md`.
