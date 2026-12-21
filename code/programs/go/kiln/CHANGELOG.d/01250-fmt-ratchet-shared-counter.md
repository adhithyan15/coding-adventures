# The fmt ratchet runs on the shared counter

`TestFmtRatchet` (KILN18 §3.5.1, issue #21842) now counts with
`guard.CountImportRefs` and compares with `guard.CompareBaseline` from
`code/packages/go/diagnostics/guard`, instead of its own copy of the
counter. The counter moved there unchanged so that the build tool runs the
same gate with the same code (KILN20 §3.5). Kiln already required
`go/diagnostics`; nothing in `go.mod` changes.

- The counting rule, the refusals (dot import of `fmt`, any
  `//go:linkname`, any symlink, a file that does not parse), the walk of
  `testdata`, the floor of 150 files and the three landmark files are the
  same, with one addition: the shared walk also refuses an entry that is
  neither a regular file nor a directory (a Windows junction, which Go
  reports as irregular rather than as a symlink, a pipe, a socket or a
  device). The counts are identical: 1,494 references in 16 directories from
  182 non-test files, against the unchanged `fmtBaseline`.
- The test's failure messages are now named constants (`msgFmtNewUse`,
  `msgFmtLowerEntry` and so on) in one block, so they can be reworded
  without touching the logic. Their text is unchanged. A drift kind the
  test does not know fails rather than passing unseen.
- `TestFmtUsesCounter`, `TestFmtWalkRefusesSymlinks`,
  `TestFmtWalkCountsPerDirectory` and `TestCompareFmtBaseline` moved with
  the counter, case for case, to `guard/ratchet_test.go`. The symlink
  control there runs on a real directory through `os.DirFS`, which is how
  this test calls the guard.
