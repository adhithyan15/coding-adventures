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

Before an artifact run, the Linux adapter checks the pinned parent directory
handle with `fstat`. The directory must belong to the effective UID, give its
owner read/write/search access, have no group or other write bit, and have no
setuid, setgid, or sticky bit. Group and other read/search access are allowed.
The adapter repeats this check immediately before each run creation. It checks
the opened child handle before returning or transferring it; the child must be
effective-UID-owned with mode exactly `0700` and no special bits. If the child
check fails after `mkdirat`, the unverified name is retained and not adopted.
`O_NOFOLLOW` rejects a final symlink, but does not prove that a later `openat`
opened the same directory `mkdirat` created. The checks do not defend against
hostile same-UID or privileged namespace changes and do not independently
enumerate ACL or filesystem policy.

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
allowlisted environment. The fixture packages under `testdata/fixtures` currently comprise 40 direct-child modules (31 existing modules plus six accumulated L/K/K2 fixtures, one import-buffer fixture, and two package-initializer fixtures). They are test inputs and are checked individually because they are nested Go modules; they are not Journal coverage evidence.

The capability analyzer currently does not recognize `go/programs/...` module
identities. The Draft records that nonpassing analyzer result without changing
the analyzer or disguising this program as a package. This tool and its fixture
results are not coverage evidence for the Journal package.
