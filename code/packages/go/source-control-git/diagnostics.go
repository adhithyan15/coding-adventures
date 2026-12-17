package gitadapter

// Problem names one reason the adapter refused or failed. Callers branch on
// it (errors.Is(err, ProblemNonZeroExit)), never on text.
type Problem uint8

const (
	ProblemNone              Problem = iota
	ProblemInvalidConfig             // no runner, bad limits, or a relative path
	ProblemInvalidRevision           // a revision git cannot be asked about safely
	ProblemIncompleteQuery           // a revision is missing
	ProblemRunFailed                 // the Runner returned an error (see Err)
	ProblemNonZeroExit               // git exited non-zero (Index is the code)
	ProblemOutputTooLarge            // the Runner returned too much output
	ProblemMalformedOutput           // git's output broke the format (Index is the field)
	ProblemUnsupportedStatus         // a status such as U (unmerged) (Index is the field)
	ProblemPathRefused               // the port refused a path (see Err)
	ProblemShallowRepository         // the repository is shallow, so history may be cut short
	problemEnd                       // one past the last; keep last
)

// String gives the problem's stable code (see tokens.go).
func (p Problem) String() string {
	if p < problemEnd {
		return problemCodes[p]
	}
	return unknownCode
}

// Error lets a Problem stand as an error, for errors.Is.
func (p Problem) Error() string { return English().Problem(p) }

// Error is a Problem with a position and, sometimes, an underlying error.
// Index is the 0-based NUL-separated field of git's output, or git's exit
// code, or -1. Err is the Runner's error or the port's refusal, passed
// through for the composer to record; its text is not ours.
type Error struct {
	Problem Problem
	Index   int
	Err     error
}

func (e *Error) Error() string { return e.Problem.Error() }

// Unwrap exposes both the Problem and the underlying error to errors.Is and
// errors.As.
func (e *Error) Unwrap() []error {
	if e.Err == nil {
		return []error{e.Problem}
	}
	return []error{e.Problem, e.Err}
}
