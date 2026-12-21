package guard

import "github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics"

// # This package's own problems
//
// The guards follow the shape they check (KILN20 §3.5): a closed Problem
// enum, codes in tokens.go, sentences in messages.go, and errors made with
// diagnostics.Wrap. A file the guard could not read or parse is an error,
// never a pass: an unread file is not a clean file.

// Problem names one reason a guard could not finish.
type Problem uint8

const (
	ProblemNone       Problem = iota
	ProblemUnlistable         // a directory could not be listed (Fields: dir)
	ProblemUnreadable         // a file could not be read (Fields: file)
	ProblemUnparsable         // a file is not valid Go (Fields: file)
	ProblemSymlink            // the ratchet's walk met a symlink (Fields: path)
	ProblemDotImport          // a dot import of the counted package (Fields: file)
	ProblemLinkname           // a //go:linkname directive (Fields: file)
	ProblemIrregular          // the ratchet's walk met a junction, pipe, socket or device (Fields: path)
	problemEnd                // one past the last; keep last
)

// String gives the problem's stable code (see tokens.go).
func (p Problem) String() string { return diagnostics.Code(p, problemCodes[:]) }

// Error gives the problem's English sentence (see messages.go), so a
// Problem is an error and errors.Is(err, ProblemUnparsable) works.
func (p Problem) Error() string { return English().Problem(p) }

// Error is this package's instantiation of the shared error.
type Error = diagnostics.Error[Problem]

// Messages is this package's instantiation of the shared catalog.
type Messages = diagnostics.Messages[Problem]
