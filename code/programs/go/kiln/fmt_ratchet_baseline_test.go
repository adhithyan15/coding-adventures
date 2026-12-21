package main

// fmtBaseline is the fmt ratchet's baseline (KILN18 §3.5.1, issue #21842;
// the gate is TestFmtRatchet in fmt_ratchet_test.go). Each key is a package
// directory, relative to this module and slash-separated ("." is the
// module root). Each value is how many references to fmt (fmt.Errorf,
// fmt.Sprintf, fmt.Stringer and so on, plus one per blank import) the
// directory's non-test .go files still make.
//
// The numbers only go down:
//
//   - When you remove uses of fmt, lower the directory's number in the same
//     change. When a directory reaches zero, delete its line.
//   - Never raise a number or add a directory. Use the package's Messages
//     catalog and injected Recorder instead (the go/source-control pattern,
//     KILN19 §5). Raising one needs the reviewed exemption of VER00 §9.2.
//
// It lives in a _test.go file so that it never ships in the kiln binary.
var fmtBaseline = map[string]int{
	".":                                      268,
	"internal/exechead":                      42,
	"internal/host":                          10,
	"internal/key":                           31,
	"internal/ledger":                        65,
	"internal/legacy":                        167,
	"internal/legacy/testdata/verify_export": 4,
	"internal/nativeaction":                  45,
	"internal/policyfix":                     1,
	"internal/recfmt":                        89,
	"internal/recmerge":                      6,
	"internal/record":                        529,
	"internal/sandbox":                       143,
	"internal/source":                        72,
	"internal/trace":                         10,
	"internal/traced":                        11,
	"testdata/declared-package-tool":         2,
}
