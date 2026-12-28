# Journal coverage gate

This Draft-only diagnostic inventories executable Go line and branch IDs and
keeps measurement disabled. Its manifest always reports
`inventory_complete=false`, `instrumentation_complete=false`,
`line_measured=false`, `branch_measured=false`, and `coverage_status="unmeasured"`.
It does not publish percentages or qualify Journal coverage.

The Linux adapter accepts caller-selected source and scratch roots plus absolute
Go and Git executables. It uses rooted source reads, verified executable
identities, explicit child environments, and a fixed per-run snapshot leaf.
Other hosts refuse before source execution or artifact creation. These are
ordinary injected Go interfaces, not generated or sealed capabilities.

Direct CLI use requires `-root`, `-expected-head`, `-go-bin`, `-git-bin`,
`-scratch-root`, `-go-cache`, `-module-cache`, `-home`, and `-path`. Cache,
module-cache, home, and the derived temporary directory must be descendants of
the clean absolute scratch root; every PATH entry must be a clean absolute
directory. Metadata contexts are limited to Linux/amd64, Linux/386, and
Windows/amd64. This does not imply measurement support on each context.

Run `sh tools/launch-tests.sh` on POSIX or
`powershell -NoProfile -ExecutionPolicy Bypass -File tools\launch-tests.ps1`
on Windows. Each launcher requires an existing scratch parent (`RUNNER_TEMP`
or an explicit `JOURNAL_COVERAGE_TEST_SCRATCH_ROOT`), creates a unique owned
child, resolves Go and Git once, and launches tests with an explicit
allowlisted environment. The fixture packages under `testdata/fixtures` are
test inputs and are checked individually because they are nested Go modules.

The capability analyzer currently does not recognize `go/programs/...` module
identities. The Draft records that nonpassing analyzer result without changing
the analyzer or disguising this program as a package. This tool and its fixture
results are not coverage evidence for the Journal package.
