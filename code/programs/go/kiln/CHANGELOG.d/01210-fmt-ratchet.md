# The fmt ratchet

Add `TestFmtRatchet` (`fmt_ratchet_test.go`), the first gate of KILN18
§3.5.1 (issue #21842): Kiln's shipped Go code is moving off `fmt`. The test
walks every non-test `.go` file under the module, including Go programs
under `testdata`, which Kiln compiles and runs. It parses only imports, so
files for every build tag count, and counts per directory the files that
import `fmt` under any name.

The counts are compared with `fmtBaseline` (`fmt_ratchet_baseline_test.go`):
107 of 179 non-test files, in 17 directories. A new directory or a higher
count fails and points at the `Messages`/`Recorder` pattern of
`go/source-control`. A lower count also fails until the baseline is lowered,
so the baseline only shrinks. A file floor and landmark files stop a broken
walk from passing vacuously, and a file that does not parse is an error.

`TestImportsFmtDetector` and `TestCompareFmtBaseline` are the gate's own
controls: plain, grouped, renamed, dot, blank and build-tagged imports are
found, look-alike paths are not, and every comparison verdict is pinned. No
production code changes.
