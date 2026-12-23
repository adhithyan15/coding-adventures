package policyfix

import "github.com/adhithyan15/coding-adventures/code/packages/go/diagnostics"

// # What can go wrong, as values
//
// Lists cannot continue without the real policy, so it panics. What it
// panics with is a value, not a sentence (KILN20, issue #21842): an *Error
// whose Problem says which step failed, and whose cause (the os or parser
// error) is kept for errors.Is and errors.As but never pasted into the text.
// A test that recovers the panic can branch on the problem:
//
//	errors.Is(recovered.(error), policyfix.ProblemHostRootsInvalid)
//
// The text a person sees when the panic is not recovered is the catalog's
// sentence for the problem (messages.go). It names the step and our own
// fixed file names, never an outside path.

// Problem names one reason the real policy could not be loaded.
type Problem uint8

const (
	ProblemNone                 Problem = iota
	ProblemNoSourceTree                 // the running binary cannot say where its source is
	ProblemToolchainsUnreadable         // toolchains.json could not be read (Err, Fields: path)
	ProblemToolchainsInvalid            // toolchains.json is not a valid toolchain list (Err, Fields: path)
	ProblemHostRootsUnreadable          // host-roots.json could not be read (Err, Fields: path)
	ProblemHostRootsInvalid             // host-roots.json is not a valid host-roots policy (Err, Fields: path)
	problemEnd                          // one past the last; keep last
)

// String gives the problem's stable code (see tokens.go).
func (p Problem) String() string { return diagnostics.Code(p, problemCodes[:]) }

// Error gives the problem's English sentence (see messages.go), so a
// Problem is an error and errors.Is(err, ProblemHostRootsInvalid) works.
func (p Problem) Error() string { return English().Problem(p) }

// Error is this package's instantiation of the shared error.
type Error = diagnostics.Error[Problem]

// Messages is this package's instantiation of the shared catalog.
type Messages = diagnostics.Messages[Problem]
