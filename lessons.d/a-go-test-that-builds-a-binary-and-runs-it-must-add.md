---
category: Cross-platform & Windows BUILD_windows
---

# A Go test that builds a binary and runs it must add .exe on Windows

**What went wrong.** `go/ca-capability-analyzer`'s public-pipeline test
(#20942) ran `go build -o <tmp>/ca-capability-analyzer .` and then
`exec.CommandContext(<tmp>/ca-capability-analyzer, ...)`. `go build -o`
writes exactly the path it is given, with no suffix. On Windows, `os/exec`
starts a suffixless path only by trying it with each PATHEXT extension
(`.exe`, `.com`, ...), and none exists, so the start failed. The test's
`exitCode` helper maps any non-`ExitError` to `-1`, so the failure read as
the program misbehaving: `exit=-1 stdout="" stderr=""`, well inside the 30 s
timeout. A sibling test in the same package already appended `.exe`, inline.
The package was red on Windows in every daily cross-OS full build from 12-09
(tracking #22497); PR CI did not run it on Windows.

**Fix.** One helper, `hostExecutableName(base)`, appends `.exe` when
`runtime.GOOS == "windows"`. Every test that builds a binary and then runs
it names the binary through it, and `hostGoTool` uses it too.

**Do differently.**
- Never spell a built executable's name by hand in a test. Use the
  package's one helper for it, and grep for `"-o"` when you add a build
  step.
- When an exec helper maps start errors to a sentinel exit code, report the
  start error itself as well. `exit=-1` with empty output is the signature of
  "never started", not of a crash.
- `GOOS=windows go vet ./...` type-checks the test files for Windows, but
  only a Windows run shows that the binary actually starts.
