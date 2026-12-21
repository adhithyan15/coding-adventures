package main

// fmtBaseline is the fmt ratchet's baseline (KILN18 §3.5.1, issue #21842;
// the gate is TestFmtRatchet in fmt_ratchet_test.go). Each key is a package
// directory, relative to this module and slash-separated ("." is the
// module root). Each value is how many non-test .go files in that directory
// still import fmt.
//
// The numbers only go down:
//
//   - When you remove fmt from a file, lower its directory's number in the
//     same change. When a directory reaches zero, delete its line.
//   - Never raise a number or add a directory. Use the package's Messages
//     catalog and injected Recorder instead (the go/source-control pattern,
//     KILN19 §5). Raising one needs the reviewed exemption of VER00 §9.2.
//
// It lives in a _test.go file so that it never ships in the kiln binary.
var fmtBaseline = map[string]int{
	".":                                      12,
	"internal/exechead":                      4,
	"internal/host":                          2,
	"internal/key":                           2,
	"internal/ledger":                        5,
	"internal/legacy":                        17,
	"internal/legacy/testdata/verify_export": 1,
	"internal/nativeaction":                  2,
	"internal/policyfix":                     1,
	"internal/recfmt":                        3,
	"internal/recmerge":                      1,
	"internal/record":                        36,
	"internal/sandbox":                       9,
	"internal/source":                        8,
	"internal/trace":                         2,
	"internal/traced":                        1,
	"testdata/declared-package-tool":         1,
}
