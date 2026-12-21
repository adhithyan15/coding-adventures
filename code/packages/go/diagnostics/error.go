package diagnostics

// # Errors that wrap without echoing
//
// Most of Kiln's fmt calls are one idiom:
//
//	return fmt.Errorf("read %s: %w", path, err)
//
// It does two jobs. The %w keeps err reachable, so a caller can still ask
// errors.Is(err, fs.ErrNotExist). And the text glues the path and err's own
// message into a new sentence. The first job is wanted; the second is what
// we are removing, because a sentence with outside data in it invites
// callers to parse it, and the data is not ours to echo.
//
// Error keeps the first job and drops the second:
//
//	return diagnostics.Wrap(ProblemReadFailed, err, diagnostics.Field{Key: keyPath, Value: path})
//
//	what                   where it goes          in Error()?
//	----                   -------------          -----------
//	which problem          Problem                yes, as the catalog's sentence
//	a position             Index                  no
//	the path               Fields                 no
//	the cause              Err (via Unwrap)       no

// NoIndex is the Index of an error that has no position.
const NoIndex = -1

// Field is one piece of outside data attached to an error or an event.
//
// Key is a token from the package's tokens.go (see IsToken), such as "path".
// Value is the data itself, exactly as it came from outside. Nothing in this
// package parses, translates or trims it, and it is never part of Error().
type Field struct {
	Key   string
	Value string
}

// Error is a problem, plus what a caller may want to know about it.
//
//   - Problem: which of the package's problems this is.
//   - Index: a position the problem applies to (a line, a field, an exit
//     code), or NoIndex.
//   - Fields: outside data (a path, a name), for a caller or a Recorder.
//   - Err: the error that caused this one, if any. Its text is not ours.
//
// A package normally names its own instantiation:
//
//	type Error = diagnostics.Error[Problem]
type Error[P Problem] struct {
	Problem P
	Index   int
	Fields  []Field
	Err     error
}

// Error returns the package's sentence for the problem and nothing else:
// not the index, not the fields, not the cause's text. So an error's text
// depends only on its Problem and on the catalog.
//
// A nil *Error (a typed nil stored in an error interface, for example as
// another error's cause) has no problem to look up, so it says
// UnknownCode instead of panicking.
func (e *Error[P]) Error() string {
	if e == nil {
		return UnknownCode
	}
	return e.Problem.Error()
}

// Unwrap exposes the Problem and, when there is one, the cause, so that
//
//	errors.Is(err, ProblemReadFailed)  matches on the problem, and
//	errors.Is(err, fs.ErrNotExist)     and errors.As(err, &pathErr)
//
// see through to the cause, just as they did through fmt.Errorf's %w.
// A nil *Error wraps nothing, so errors.Is and errors.As stop there
// instead of panicking.
func (e *Error[P]) Unwrap() []error {
	if e == nil {
		return nil
	}
	if e.Err == nil {
		return []error{e.Problem}
	}
	return []error{e.Problem, e.Err}
}

// Fail returns an error for problem p with no position and no cause.
func Fail[P Problem](p P, fields ...Field) error {
	return &Error[P]{Problem: p, Index: NoIndex, Fields: copyFields(fields)}
}

// FailAt returns an error for problem p at position index.
func FailAt[P Problem](p P, index int, fields ...Field) error {
	return &Error[P]{Problem: p, Index: index, Fields: copyFields(fields)}
}

// Wrap returns an error for problem p caused by cause. A nil cause is
// allowed and gives the same error as Fail.
func Wrap[P Problem](p P, cause error, fields ...Field) error {
	return &Error[P]{Problem: p, Index: NoIndex, Fields: copyFields(fields), Err: cause}
}

// copyFields keeps an error's fields its own. A caller that passes a slice
// with "fields..." and then reuses that slice must not change an error it
// has already returned. No fields gives nil, not an empty slice.
func copyFields(fields []Field) []Field {
	if len(fields) == 0 {
		return nil
	}
	return append([]Field(nil), fields...)
}
