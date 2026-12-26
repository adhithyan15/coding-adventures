package guard

// # Stable tokens
//
// Every fixed string a machine reads: file names the guards recognise,
// field keys, and problem codes. Never translated.

// The two files that may hold sentence-like literals (KILN19 §5).
const (
	messagesFile = "messages.go"
	tokensFile   = "tokens.go"
)

// Go source naming.
const (
	goSuffix   = ".go"
	testSuffix = "_test.go"
	currentDir = "."
)

// Import names and the directive the reference ratchet recognises.
const (
	dotImport         = "."
	blankImport       = "_"
	linknameDirective = "//go:linkname"
)

// Field keys on this package's errors.
const (
	keyDir  = "dir"
	keyFile = "file"
	keyPath = "path"
)

// Problem codes, used by Problem.String and in log records.
var problemCodes = [problemEnd]string{
	ProblemNone:       "none",
	ProblemUnlistable: "unlistable",
	ProblemUnreadable: "unreadable",
	ProblemUnparsable: "unparsable",
	ProblemSymlink:    "symlink",
	ProblemDotImport:  "dot-import",
	ProblemLinkname:   "linkname",
	ProblemIrregular:  "irregular",
}
