package main

// fmtBaseline is the fmt ratchet's baseline (KILN18 §3.5.1, issue #21842;
// the gate is TestFmtRatchet in fmt_ratchet_test.go). Each key is a package
// directory, relative to this module and slash-separated ("." is the
// module root). Each value is how many references to fmt (fmt.Errorf,
// fmt.Sprintf, fmt.Stringer and so on, plus one per blank import) the
// directory's non-test .go files still make.
//
// Recorded on 2026-12-21: 587 references in 11 directories, from 30 of
// the 53 non-test files. Directories with no entry (internal/cache,
// internal/gitdiff, internal/gitexec, internal/gitrunner,
// internal/globmatch, internal/graphdiff, internal/pkgmeta,
// internal/siteinputs) already make none, and must stay that way.
//
// The numbers only go down:
//
//   - When you remove uses of fmt, lower the directory's number in the same
//     change. When a directory reaches zero, delete its line.
//   - Never raise a number or add a directory. Use the package's Messages
//     catalog and injected Recorder instead (code/packages/go/diagnostics,
//     KILN20). Raising one needs the reviewed exemption of VER00 §9.2.
//
// It lives in a _test.go file so that it never ships in the build-tool
// binary.
var fmtBaseline = map[string]int{
	".":                  227,
	"internal/cigates":   29,
	"internal/cmdrender": 6,
	"internal/discovery": 1,
	"internal/executor":  6,
	"internal/hasher":    105,
	"internal/plan":      34,
	"internal/reporter":  11,
	"internal/resolver":  31,
	"internal/starlark":  7,
	"internal/validator": 116,
}
