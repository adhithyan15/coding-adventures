// Package diagnostics is the one shape every Kiln and build-tool package
// uses to say what went wrong, without fmt and without putting outside text
// into its messages (KILN20, issue #21842).
//
// # The idea in one paragraph
//
// A package that refuses something returns a value, not a sentence. The
// value names one problem from a closed list the package owns (its Problem
// enum). It may also carry a position, some outside data, and the error
// that caused it. The sentence a person reads comes from the package's
// catalog (its messages.go), looked up by problem, so it can be reworded or
// translated without touching code, and it never contains a path, a name or
// another error's text. Programs branch on the value (errors.Is, errors.As);
// people read the catalog's sentence; logs get structured fields.
//
// # Why
//
//  1. Portability. Some hosts, such as a browser running WebAssembly or a
//     very small runtime, may not offer fmt, or may want diagnostics
//     somewhere other than a text stream. This package imports only errors
//     and strconv, neither of which imports fmt.
//  2. Nothing to depend on (Hyrum's Law: with enough users, every
//     observable behaviour is depended on by somebody). If an error's text
//     is only "the catalog's sentence for this problem", there is nothing in
//     it worth parsing, so nobody parses it, so the text can change.
//
// # What a package writes, and what this package gives it
//
//	the package writes             this package gives
//	------------------             ------------------
//	type Problem uint8 (closed)    the Problem constraint it satisfies
//	problemCodes in tokens.go      Code, CodesValid, IsToken
//	English() in messages.go       Messages[P], MessagesComplete
//	                               Error[P], Fail, FailAt, Wrap
//	                               Event[P], EventOf, RenderEvent
//	                               Recorder[E], Discard[E]
//
// The test double for a Recorder is in the simulated subpackage, and the
// guard tests (no fmt import, no inline sentence) are in the guard
// subpackage, so neither is ever linked into a shipped binary.
package diagnostics

// Problem is the constraint a package's problem enum satisfies.
//
// The enum is the package's own type, such as
//
//	type Problem uint8
//
// so the generic functions here are instantiated per package. Two packages
// whose problems happen to share a number can never be confused: a
// policyfix.Problem and a guard.Problem are different types, and
// errors.Is compares type and value.
//
//   - ~uint8 | ~uint16: the enum is a small unsigned integer, counted from 0,
//     so it can index the code table and the catalog. 65,536 problems is
//     far more than any package needs.
//   - String: the problem's stable code, from the package's tokens.go. Codes
//     go into logs and are never translated.
//   - Error: the problem's sentence, from the package's English() catalog.
//     This makes a Problem an error by itself, which is what lets callers
//     write errors.Is(err, ProblemReadFailed).
type Problem interface {
	~uint8 | ~uint16
	String() string
	Error() string
}

// Code is the body of a package's Problem.String method. It returns the
// problem's code from the package's code table, or UnknownCode when p is
// outside the table or its entry is empty:
//
//	func (p Problem) String() string { return diagnostics.Code(p, problemCodes[:]) }
func Code[P Problem](p P, codes []string) string {
	if i := int(p); i < len(codes) && codes[i] != "" {
		return codes[i]
	}
	return UnknownCode
}

// CodesValid reports whether codes has exactly one code per problem from 0
// up to (not including) end, every code is a token (see IsToken), and no
// code repeats. A package's tests call it on its code table:
//
//	diagnostics.CodesValid(problemCodes[:], problemEnd)
//
// Codes are a log format: two problems with one code, or a code with a
// space in it, would make records ambiguous.
func CodesValid[P Problem](codes []string, end P) bool {
	if len(codes) != int(end) {
		return false
	}
	seen := make(map[string]bool, len(codes))
	for _, c := range codes {
		if !IsToken(c) || seen[c] {
			return false
		}
		seen[c] = true
	}
	return true
}

// IsToken reports whether s is a machine token: one or more words of
// lowercase ASCII letters and digits, joined by single hyphens.
//
//	read-failed       yes
//	utf8              yes
//	Read-Failed       no  (upper case)
//	read--failed      no  (empty word)
//	-read             no  (empty first word)
//	read failed       no  (space)
//	""                no
//
// Problem codes and Field keys are tokens, so a log line built from them
// can be split on spaces and "=" without any quoting rules.
func IsToken(s string) bool {
	if s == "" {
		return false
	}
	prevHyphen := true // a leading hyphen counts as following "nothing"
	for i := 0; i < len(s); i++ {
		c := s[i]
		switch {
		case c >= 'a' && c <= 'z', c >= '0' && c <= '9':
			prevHyphen = false
		case c == '-' && !prevHyphen:
			prevHyphen = true
		default:
			return false
		}
	}
	return !prevHyphen // no trailing hyphen
}
