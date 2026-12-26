# Say "coverage not collected" instead of "below 80" (#22497)

A .NET package whose test host is killed before coverlet.msbuild writes its
hits file fails with every module at 0% and coverlet's "The minimum line
coverage is below the specified 80". That reads like missing tests. The real
cause is a lost hits file: vstest's `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT` (100 ms
by default) ran out before the test host's exit handler wrote it.

## Added

- `internal/reporter/coverage.go`: `coverletNoCoverageData` recognises a
  failed coverlet threshold whose last module table reads 0% line and 0%
  method in every row, or coverlet's own `Hits file … not found` (only logged
  at `-v:d`). Branch coverage is ignored because a module with no branches
  reports 100% even when nothing ran.
- `FormatReport` prints `COVERAGE NOT COLLECTED: …` right under such a
  package's `--- FAILED:` header, naming both possible causes and the lesson.
- `PrintCoverageAnnotations` (called after the report) writes one
  `::error title=.NET coverage not collected::` annotation per such package
  when `GITHUB_ACTIONS=true`. Package names are escaped so they cannot start a
  second workflow command. No fmt, per the fmt ratchet.

Diagnosis only: no `BuildResult.Status` is read for anything but `failed`, and
none is changed, so a failure can never turn into a pass. Tests use a real
captured log from `fsharp/csharp-parser` and nine negative controls (real low
coverage, a method entered, one of two modules hit, a test failure instead of
a threshold failure, no table, an empty table, empty output, an earlier
all-zero table, a zero table after the failure).
