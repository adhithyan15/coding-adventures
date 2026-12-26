package policyfix

// # Stable tokens
//
// Every fixed string a machine reads: where the real policy is, relative to
// this source file, the policy's file names, the field key for a path, and
// the problem codes. These are never translated.

// policyDirFromHere walks from this file's directory,
// <repo>/code/programs/go/kiln/internal/policyfix, up to <repo>/code and
// down to <repo>/code/kiln/legacy, where the committed policy lives.
var policyDirFromHere = []string{"..", "..", "..", "..", "..", "kiln", "legacy"}

// The policy's two files: host-roots.json is checked against the toolchains
// that toolchains.json declares, so both are read.
const (
	toolchainsFile = "toolchains.json"
	hostRootsFile  = "host-roots.json"
)

// keyPath names the file a problem is about, in an error's Fields.
const keyPath = "path"

// Problem codes, used by Problem.String and in log records.
var problemCodes = [problemEnd]string{
	ProblemNone:                 "none",
	ProblemNoSourceTree:         "no-source-tree",
	ProblemToolchainsUnreadable: "toolchains-unreadable",
	ProblemToolchainsInvalid:    "toolchains-invalid",
	ProblemHostRootsUnreadable:  "host-roots-unreadable",
	ProblemHostRootsInvalid:     "host-roots-invalid",
}
