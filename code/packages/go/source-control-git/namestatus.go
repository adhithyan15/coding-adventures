package gitadapter

import (
	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
)

// ParseNameStatus reads the output of git diff --name-status -z and turns it
// into the port's neutral changes.
//
// The format is a run of NUL-terminated fields. Each record is a status
// field followed by one path, or by two paths for a rename or copy:
//
//	"M\x00code/a.go\x00"                      modified
//	"R087\x00old/name\x00new/name\x00"        renamed, 87% similar
//
// Git's statuses mean more than the port's three kinds, so they are
// translated here and nowhere else:
//
//	git status          port changes
//	A                   added
//	M                   modified
//	D                   deleted
//	T (type changed)    modified
//	R (renamed)         deleted old, added new
//	C (copied)          added new
//	U, X, B, other      refused: the answer cannot be trusted
//
// The adapter asks for --no-renames, so R and C should not appear; they are
// still translated correctly, in case a future git or a different caller
// produces them. The parser is strict: a missing final NUL, an empty field,
// a malformed score, or more than maxChanges changes is refused.
func ParseNameStatus(out []byte, maxChanges int) ([]sc.Change, error) {
	if len(out) == 0 {
		return nil, nil
	}
	if out[len(out)-1] != 0 {
		return nil, &Error{Problem: ProblemMalformedOutput, Index: -1}
	}
	fields := splitFields(out[:len(out)-1])
	var changes []sc.Change
	add := func(path string, kind sc.Kind) bool {
		if len(changes) >= maxChanges {
			return false
		}
		changes = append(changes, sc.Change{Path: path, Kind: kind})
		return true
	}
	for i := 0; i < len(fields); {
		status := fields[i]
		paths := 1
		if len(status) > 0 && (status[0] == statusRenamed || status[0] == statusCopied) {
			paths = 2
		}
		if !validStatus(status) {
			if len(status) > 0 && isLetter(status[0]) && !isKnown(status[0]) {
				return nil, &Error{Problem: ProblemUnsupportedStatus, Index: i}
			}
			return nil, &Error{Problem: ProblemMalformedOutput, Index: i}
		}
		if i+paths >= len(fields) {
			return nil, &Error{Problem: ProblemMalformedOutput, Index: i}
		}
		first := fields[i+1]
		var second string
		if paths == 2 {
			second = fields[i+2]
		}
		if first == "" || (paths == 2 && second == "") {
			return nil, &Error{Problem: ProblemMalformedOutput, Index: i + 1}
		}
		ok := true
		switch status[0] {
		case statusAdded:
			ok = add(first, sc.Added)
		case statusModified, statusTypeChanged:
			ok = add(first, sc.Modified)
		case statusDeleted:
			ok = add(first, sc.Deleted)
		case statusRenamed:
			ok = add(first, sc.Deleted) && add(second, sc.Added)
		case statusCopied:
			ok = add(second, sc.Added)
		}
		if !ok {
			return nil, &Error{Problem: ProblemOutputTooLarge, Index: i}
		}
		i += 1 + paths
	}
	return changes, nil
}

// splitFields splits on NUL without copying more than the field strings.
func splitFields(b []byte) []string {
	var out []string
	start := 0
	for i, c := range b {
		if c == 0 {
			out = append(out, string(b[start:i]))
			start = i + 1
		}
	}
	return append(out, string(b[start:]))
}

// validStatus accepts A, M, D, T alone, and R or C followed by a similarity
// score of one to three digits no greater than 100.
func validStatus(s string) bool {
	if len(s) == 0 {
		return false
	}
	switch s[0] {
	case statusAdded, statusModified, statusDeleted, statusTypeChanged:
		return len(s) == 1
	case statusRenamed, statusCopied:
		digits := s[1:]
		if len(digits) == 0 || len(digits) > 3 {
			return false
		}
		n := 0
		for i := 0; i < len(digits); i++ {
			if digits[i] < '0' || digits[i] > '9' {
				return false
			}
			n = n*10 + int(digits[i]-'0')
		}
		return n <= 100
	}
	return false
}

// isKnown reports whether c is a status letter the adapter understands at
// all; a known letter in a malformed field is malformed, not unsupported.
func isKnown(c byte) bool {
	switch c {
	case statusAdded, statusModified, statusDeleted, statusTypeChanged, statusRenamed, statusCopied:
		return true
	}
	return false
}
