---
category: Testing & coverage
---

# coverlet.msbuild flushes hits at process exit, and vstest's shutdown timeout can kill it first; coverage then reads 0%

### What went wrong

`fsharp/csharp-parser` failed main's scheduled full build once in 19 runs
(#22497) with its one test passing and this table:

```
| CodingAdventures.CSharpParser | 0%   | 100%   | 0%     |
coverlet.msbuild.targets(72,5): error : The minimum line coverage is below the specified 80
```

`fsharp/conduit` showed the same thing on macOS in August (#11859); nobody
could explain it, so its coverage gate was turned off.

It is a race inside the toolchain, not a package bug. With
`/p:CollectCoverage=true`, coverlet.msbuild instruments the DLL, and the
instrumented code writes a hits file from the test host's `ProcessExit`
handler. When the tests finish, vstest asks the test host to exit, waits
`VSTEST_TESTHOST_SHUTDOWN_TIMEOUT` milliseconds, and then kills it.
In microsoft/vstest `ProxyOperationManager.Close`
(`src/Microsoft.TestPlatform.CrossPlatEngine/Client/ProxyOperationManager.cs`,
the same in v17.12.0 and v17.14.x) it is read with `int.TryParse` and defaults
to **100 ms**. `DotnetTestHostManager.CleanTestHostAsync` then terminates the
process unconditionally. If the kill wins, no hits file is written, every
counter reads zero, and the threshold fails. coverlet logs
`[coverlet] Hits file:'…' not found for module: '…'` only at `-v:d`, so a
normal log looks like an under-tested package. coverlet's own
`Documentation/KnownIssues.md` ("VSTest stops process execution early")
describes the same thing.

Reproduced locally (SDK 9.0.118, vstest 17.12.0) on a scratch copy of the
package:

| Setting | Result |
|---|---|
| timeout `0` | 0% in 10 of 10 runs (the exact CI table) |
| default 100 ms | 100% in 10 of 10 runs (on an idle machine) |
| test host exit slowed by 2 s, default 100 ms | 0% in 3 of 3 runs |
| test host exit slowed by 2 s, `30000` | 100% in 10 of 10 runs |
| unmodified package, `30000` | 100% in 12 of 12 runs, 2.8 to 5.8 s each |
| test host exit slowed by 40 s, `30000` | killed after 30 s, 0% (the bound still holds) |

The slow exit was a scratch-only `ProcessExit` handler that sleeps and was
registered before coverlet's handler, which stands in for a loaded runner.

### The fix (a stopgap)

`.github/workflows/ci.yml` sets `VSTEST_TESTHOST_SHUTDOWN_TIMEOUT: "30000"`
in the `build` job's `env:`, so it applies to every OS row and every .NET
BUILD without editing any package. `Wait` returns as soon as the test host
exits, so a healthy package pays nothing. A hung test host is still killed,
after 30 s rather than 0.1 s. `code/scripts/tests/test_ci_vstest_shutdown_timeout.py`
pins it, and is registered in `code/scripts/portfolio_checks.d/`.

The build tool's report also names the failure. When a FAILED package's
output shows coverlet's threshold error and every module in its table reads
0% line and 0% method (or coverlet said `Hits file … not found`), the report
prints `COVERAGE NOT COLLECTED: …` under the package's `--- FAILED:` header.
On GitHub Actions it also emits an `::error title=.NET coverage not collected::`
annotation (`internal/reporter/coverage.go`). The status is untouched: the
package still fails.

This is only a bigger timing budget, not a deterministic fix. Under enough
load the kill can still win; the message above then says what happened.

### Deliberately not done

- **Switching to the in-process collector** (`--collect:"XPlat Code Coverage"`,
  coverlet.collector). It writes its results through the data-collector
  protocol before the host is killed, and in the #22497 triage it survived timeout `0` in 3 of 3 runs.
  But it means editing about 230 .NET BUILD files and adding a threshold
  checker. Our own .NET coverage tool is being specified instead, so those
  project files will change once, to the new tool, rather than twice.
- **Lowering the threshold or skipping a test.** Never.

### What to do differently

- A .NET package that reads 0% line and 0% method coverage while its tests
  pass has lost its hits file. Before hunting for missing tests, rerun with
  `-v:d` and look for `Hits file … not found`.
- When a tool writes results "at exit", find out who decides when the exit
  happens and how long they wait.
