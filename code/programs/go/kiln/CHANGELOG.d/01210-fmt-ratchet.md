# The fmt ratchet

Add `TestFmtRatchet` (`fmt_ratchet_test.go`), the first gate of KILN18
§3.5.1 (issue #21842): Kiln's shipped Go code is moving off `fmt`. The test
walks every non-test `.go` file under the module, including Go programs
under `testdata`, which Kiln compiles and runs. Files are parsed without
build tags, so every platform's files count on every host. Per directory it
counts the references to `fmt`: each selector such as `fmt.Errorf` or
`fmt.Stringer` under the file's local name for the import (renames
followed; a local that shadows the name is counted too, which can only
overcount), plus one per blank import.

The counts are compared with `fmtBaseline` (`fmt_ratchet_baseline_test.go`):
1,495 references in 17 directories, from 107 of 179 non-test files. A new
directory or a higher count fails and points at the `Messages`/`Recorder`
pattern of `go/source-control`. A lower count also fails until the baseline
is lowered, so the baseline only shrinks. The walk fails closed on a dot
import of `fmt` (its uses cannot be counted), on any `//go:linkname` (it can
reach `fmt` without importing it), on any symlink (the go tool
compiles through a symlinked directory the walk would not enter), on a file
that does not parse, and on seeing fewer files than a floor or missing a
landmark file.

`TestFmtUsesCounter`, `TestFmtWalkRefusesSymlinks`,
`TestFmtWalkCountsPerDirectory` and `TestCompareFmtBaseline` are the gate's
own controls. The gate sees direct uses only: a wrapper exported by a file
that already uses `fmt` is not counted, and a function value or type alias of
an `fmt` name counts once however often it is used (KILN18 §3.4's analyzer
closes both),
and `fmt` still reaches the binary through the standard library and in-repo
dependencies. No production code changes.
