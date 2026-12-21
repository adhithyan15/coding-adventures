# The fmt ratchet (#21842)

Add `TestFmtRatchet` (`fmt_ratchet_test.go`), the KILN18 §3.5.1 gate that
Kiln already runs: the build tool's shipped Go code is moving off `fmt`.
No production code changes.

## Added

- The test counts with `guard.CountImportRefs` from
  `code/packages/go/diagnostics/guard`. That is Kiln's counter, moved into
  the shared module in the same change so both programs run one
  implementation. It walks every non-test `.go` file under the module,
  `testdata` included (today `testdata` holds no `.go` file, so the first
  one added is counted). Files are parsed without build tags. Per
  directory, it counts each selector under the file's local name for
  `fmt`, with renames followed and shadows counted (which can only
  overcount), plus one per blank import.
- The counts are compared with `fmtBaseline`
  (`fmt_ratchet_baseline_test.go`): 587 references in 11 directories, from
  30 of the 53 non-test files. `.` has 232, `internal/validator` 116,
  `internal/hasher` 105, `internal/plan` 34, `internal/resolver` 31,
  `internal/cigates` 29, `internal/reporter` 20, `internal/starlark` 7,
  `internal/cmdrender` 6, `internal/executor` 6 and `internal/discovery`
  1. The other eight directories (`internal/cache`, `internal/gitdiff`,
  `internal/gitexec`, `internal/gitrunner`, `internal/globmatch`,
  `internal/graphdiff`, `internal/pkgmeta`, `internal/siteinputs`) have no
  entry, so their first use of `fmt` fails.
- A new directory or a higher count fails and points at the
  `Messages`/`Recorder` shape of `go/diagnostics` (KILN20). A lower count
  also fails until the baseline is lowered, and a directory at zero must
  leave the map, so the baseline only shrinks. The walk fails closed on a
  dot import of `fmt`, any `//go:linkname`, any symlink or other entry
  that is neither a regular file nor a directory (such as a Windows
  junction), a file that does not parse, fewer than 45 files seen, or a missed landmark (`main.go`,
  `internal/gitdiff/gitdiff.go`, `internal/validator/validator.go`).
- The test's failure messages are named constants in one block, as Kiln's
  now are, and a drift kind it does not know fails rather than passing.
- `go.mod` requires the in-repo `go/diagnostics` module through a
  `replace`, as it does the other in-repo modules. Only this test imports
  it, so nothing new is linked into the binary.

## Not claimed

The gate sees direct uses only. A wrapper exported by a file that already
uses `fmt` is not counted where it is called, and a function value or type
alias of an `fmt` name counts once however often it is used. KILN18 §3.4's
analyzer closes both. `fmt` still reaches the binary through the standard
library and through in-repo dependencies such as `starlark-interpreter`.
